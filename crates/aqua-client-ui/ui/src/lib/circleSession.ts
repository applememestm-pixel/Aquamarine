import { writable } from "svelte/store";
import { streamSrc } from "./media";
import { attachMediaPosition,mediaAccountScope,messagePositionKey } from "./mediaPositions";

export interface CircleIdentity { chatId: string; messageId: string; src: string; allowFloat: boolean }
interface CircleSession extends CircleIdentity {
  video: HTMLVideoElement;
  account: string;
  host: HTMLElement | null;
  source: ReturnType<typeof streamSrc>;
  position?: ReturnType<typeof attachMediaPosition>;
}
export const activeCircle = writable<HTMLVideoElement | null>(null);
export const floatingCircle = writable<CircleSession | null>(null);
const mounted = new Set<CircleSession>();
let active: CircleSession | null = null;
let floatHost: HTMLElement | null = null;
let account = "";
let visibleChat = "";
let eligible = false;

function dispose(s: CircleSession) {
  s.position?.flush();s.position?.destroy();
  s.source.destroy();
  s.video.pause();
  s.video.removeAttribute("src");
  s.video.load();
  s.video.remove();
}
function floatOrAttach() {
  const s = active;
  if (!s) return;
  if (!eligible || s.account !== account) { stopCircle(); return; }
  if (visibleChat === s.chatId && s.host?.isConnected) {
    if (s.video.parentElement !== s.host) {
      const playing = !s.video.paused && !s.video.ended;
      s.host.append(s.video);
      if (playing) void s.video.play().catch(() => {});
    }
    floatingCircle.set(null);
    return;
  }
  if (!s.allowFloat || !floatHost) { stopCircle(); return; }
  if (s.video.parentElement !== floatHost) {
    const playing = !s.video.paused && !s.video.ended;
    floatHost.append(s.video);
    if (playing) void s.video.play().catch(() => {});
  }
  floatingCircle.set(s);
}
export function setCircleContext(nextAccount: string, chat: string, enabled: boolean) {
  if (account !== nextAccount || !enabled) stopCircle();
  account = nextAccount;
  visibleChat = chat;
  eligible = enabled;
  floatOrAttach();
}
export function setCircleFloatHost(host: HTMLElement | null) {
  floatHost = host;
  if (active) floatOrAttach();
}
export function stopCircle() {
  const s = active;
  active = null;
  activeCircle.set(null);
  floatingCircle.set(null);
  if (!s) return;
  s.position?.flush();s.video.pause();
  if (s.host?.isConnected) s.host.append(s.video);
  else dispose(s);
}
export function toggleCircle(video: HTMLVideoElement, session?: CircleSession) {
  const current = session ?? active;
  if (!current || current.video !== video) return;
  if (active === current && !video.paused && !video.ended) { video.pause(); return; }
  if (!eligible || current.account !== account) return;
  if (active && active !== current) stopCircle();
  active = current;
  activeCircle.set(video);
  if (video.ended) video.currentTime = 0;
  video.loop = false;
  void video.play().catch(() => { if (active === current) stopCircle(); });
  floatOrAttach();
}
/**
 * Native hardware volume key: resume/unmute only the user's already selected,
 * actually visible round note. Never pick an inactive/offscreen message or
 * bypass the same account/TTL/protected-content restriction used to float it.
 */
export function resumeSelectedCircleWithSound(): boolean {
  const s = active;
  if (!s || !eligible || s.account !== account || !s.allowFloat || s.video.ended ||
      s.video.seeking || document.visibilityState !== "visible" || !document.hasFocus() ||
      document.querySelector("dialog[open], [aria-modal='true']")) return false;
  const video = s.video;
  const inline = s.host?.isConnected && video.parentElement === s.host && visibleChat === s.chatId;
  const floated = !!floatHost && video.parentElement === floatHost && floatHost.isConnected;
  if (!inline && !floated) return false;
  const surface = video.closest(".circle-visual, .floating-circle");
  if (!surface || surface.querySelector(".ring-visual.dragging")) return false;
  const rect = video.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return false;
  const center = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
  // The center must be hit-testable inside the video surface (not scrolled
  // underneath the composer/header, or covered by a modal/other overlay).
  if (!center || !surface.contains(center)) return false;
  // Do not steal a hardware volume adjustment from another playing sound.
  for (const other of document.querySelectorAll<HTMLMediaElement>("audio,video")) {
    if (other !== video && !other.paused && !other.ended && !other.muted && other.volume > 0) return false;
  }
  const wasMuted = video.muted;
  video.muted = false;
  if (video.paused) void video.play().catch(() => {
    if (active === s) video.muted = wasMuted;
  });
  return true;
}

export function mountCircle(host: HTMLElement, identity: CircleIdentity) {
  let s: CircleSession;
  if (active && active.account === account && active.chatId === identity.chatId && active.messageId === identity.messageId && active.src === identity.src) {
    s = active;
    s.host = host;
    s.allowFloat = identity.allowFloat;
    floatOrAttach();
  } else {
    const video = document.createElement("video");
    video.className = "circle-vid";
    video.playsInline = true;
    video.preload = "metadata";
    video.muted = true;
    const source = streamSrc(video, identity.src);
    s = { ...identity, video, source, host, account };
    if(identity.allowFloat)s.position=attachMediaPosition(video,messagePositionKey(identity.chatId,identity.messageId),mediaAccountScope());
    video.addEventListener("ended", () => {
      if (active !== s) return;
      // Only currently mounted, ordinary circles in the same visible conversation.
      // Never query history or fetch another message to build this queue.
      const host = s.host;
      const next = eligible && s.allowFloat && s.account === account && visibleChat === s.chatId && host?.isConnected
        ? [...mounted].filter(n => n !== s && n.host?.isConnected && n.allowFloat &&
            n.account === account && n.chatId === s.chatId &&
            !!(host.compareDocumentPosition(n.host) & Node.DOCUMENT_POSITION_FOLLOWING))
          .sort((a,b) => a.host!.compareDocumentPosition(b.host!) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1)[0]
        : undefined;
      const muted = video.muted;
      stopCircle();
      if (next) { next.video.muted = muted; toggleCircle(next.video,next); }
    });
    host.append(video);
  }
  mounted.add(s);
  const click = () => toggleCircle(s.video, s);
  s.video.addEventListener("click", click);
  return {
    video: s.video,
    toggle: click,
    update(next: CircleIdentity) {
      // A later policy update (for example a TTL fetched on open) is
      // respected immediately. Never transition a protected note outside.
      if(!next.allowFloat&&s.position){s.position.destroy();s.position.forget();s.position=undefined;}
      else if(next.allowFloat&&!s.position)s.position=attachMediaPosition(s.video,messagePositionKey(s.chatId,s.messageId),mediaAccountScope());
      s.allowFloat = next.allowFloat;
      if (active === s && !s.allowFloat && visibleChat !== s.chatId) stopCircle();
    },
    destroy() {
      s.video.removeEventListener("click", click);
      if (s.host === host) { mounted.delete(s); s.host = null; }
      if (active === s) {
        if (s.allowFloat && floatHost) floatOrAttach();
        else stopCircle();
      } else dispose(s);
    },
  };
}
