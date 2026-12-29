import { parseNote } from "./note-tree.ts";

self.onmessage = (event: MessageEvent<string>) => {
  self.postMessage(parseNote(event.data));
};
