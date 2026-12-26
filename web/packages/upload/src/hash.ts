/**
 * The upload queue's `Stube-Blake3` (files design D21): BLAKE3 computed in a worker. Workers are
 * kept for the next file, so a batch of small files starts no worker per file. Null sends no
 * hash; the server computes its own either way.
 */
const idle: Worker[] = [];

const spawn = (): Worker =>
  new Worker(new URL("./hash.worker.ts", import.meta.url), { type: "module" });

export function hashInWorker(
  file: File,
  signal: AbortSignal,
  onRead?: (fraction: number) => void,
): Promise<string | null> {
  // Test environments have no workers; browsers all do.
  if (typeof Worker === "undefined") return Promise.resolve(null);
  return new Promise((resolve, reject) => {
    let worker: Worker;
    try {
      worker = idle.pop() ?? spawn();
    } catch (error) {
      // A browser that refuses the worker, e.g. by policy, uploads without the hash.
      console.error(error);
      resolve(null);
      return;
    }
    const settle = (keep: boolean): void => {
      signal.removeEventListener("abort", abort);
      worker.onmessage = null;
      worker.onerror = null;
      if (keep) idle.push(worker);
      else worker.terminate();
    };
    const abort = (): void => {
      settle(false);
      reject(signal.reason as Error);
    };
    signal.addEventListener("abort", abort, { once: true });
    worker.onmessage = (event: MessageEvent<number | string | null>) => {
      if (typeof event.data === "number") {
        onRead?.(event.data / file.size);
        return;
      }
      settle(true);
      resolve(event.data);
    };
    worker.onerror = (event) => {
      event.preventDefault();
      settle(false);
      resolve(null);
    };
    worker.postMessage(file);
  });
}
