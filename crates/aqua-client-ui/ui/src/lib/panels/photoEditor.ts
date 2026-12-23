/** Opening state of PhotoEditor — kept out of the component so the component itself can load lazily. */
import { writable, get as getStore } from "svelte/store";

export interface EditRequest {
  path: string;
  bytes: number[];
  mime: string;
  name: string;
  peerId: string;
  /** Optional caption for a picked photo, sent with the edited image. */
  caption?: string;
  /** Hand the edited picture back instead of sending it (a story). */
  deliver?: (name: string, mime: string, bytes: number[]) => Promise<void>;
  /** The main button's label when `deliver` is set. */
  doneLabel?: string;
  resolve: (sent: boolean) => void;
}

export const editorState = writable<EditRequest | null>(null);

/** Open the editor for an image. Resolves with `true` if the user
 *  sent the edited image (the caller should then NOT send the
 *  original), `false` if cancelled. */
export function editAndSend(req: Omit<EditRequest, "resolve">): Promise<boolean> {
  return new Promise((resolve) => {
    editorState.set({ ...req, resolve });
  });
}

export function closeEditor(sent = false) {
  const s = getStore(editorState);
  if (s) s.resolve(sent);
  editorState.set(null);
}

export interface VideoEditRequest {
  peerId: string;
  path: string;
  url: string;
  caption: string;
  deliver?: (path: string, caption: string) => void;
  resolve: (sent: boolean) => void;
}

export const videoEditorState = writable<VideoEditRequest | null>(null);

export function editVideoAndSend(request: Omit<VideoEditRequest, "resolve">): Promise<boolean> {
  return new Promise((resolve) => {
    videoEditorState.set({ ...request, resolve });
  });
}

export function closeVideoEditor(sent = false) {
  const request = getStore(videoEditorState);
  videoEditorState.set(null);
  request?.resolve(sent);
}
