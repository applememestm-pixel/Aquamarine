/** Feature detection, not OS sniffing: WebKitGTK 2.54 deliberately removed
 * WebRTC at build time; setting its enable-webrtc property cannot restore it.
 * A future supported engine may expose it again without an Aqua update. */
export function rtcAvailable(env: { RTCPeerConnection?: unknown } = globalThis): boolean {
  return typeof env.RTCPeerConnection === "function";
}
export const RTC_UNAVAILABLE = "Calls are unavailable in this web engine (WebRTC is missing). Use Aquamarine on a supported device.";
export const RTC_PEER_UNAVAILABLE = "The other device's web engine does not support calls.";
