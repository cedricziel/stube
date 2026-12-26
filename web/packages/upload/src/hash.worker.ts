/** Hashes each posted file off the window's thread; answers its BLAKE3 hex, or null on failure. */
import { blake3Hex } from "./blake3.ts";

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<File>) => Promise<void>) | null;
  onmessageerror: (() => void) | null;
  postMessage(hex: string | null): void;
};

// A file that cannot reach the worker still gets an answer.
scope.onmessageerror = () => {
  scope.postMessage(null);
};

scope.onmessage = async (event) => {
  try {
    scope.postMessage(await blake3Hex(event.data));
  } catch (error) {
    console.error(error);
    scope.postMessage(null);
  }
};
