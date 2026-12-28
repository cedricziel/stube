/**
 * Hashes each posted file off the window's thread. Posts the bytes read, once per percent, then
 * the BLAKE3 hex, or null on failure.
 */
import { blake3Hex } from "./blake3.ts";

const scope = self as unknown as {
  onmessage: ((event: MessageEvent<File>) => Promise<void>) | null;
  onmessageerror: (() => void) | null;
  postMessage(message: number | string | null): void;
};

// A file that cannot reach the worker still gets an answer.
scope.onmessageerror = () => {
  scope.postMessage(null);
};

scope.onmessage = async (event) => {
  try {
    const step = Math.max(1, event.data.size / 100);
    let next = step;
    scope.postMessage(
      await blake3Hex(event.data, (bytes) => {
        if (bytes < next) return;
        next = bytes + step;
        scope.postMessage(bytes);
      }),
    );
  } catch (error) {
    console.error(error);
    scope.postMessage(null);
  }
};
