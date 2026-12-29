/**
 * Blob storage's resumable uploads (spec `resumable-uploads`), for every module UI that sends
 * files.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";

export async function send(
  api: ApiAccess,
  path: string,
  init: Omit<RequestInit, "headers"> & {
    readonly headers?: Readonly<Record<string, string>>;
  },
): Promise<Response> {
  const response = await api.fetch(path, {
    ...init,
    headers: { accept: "application/json", ...init.headers },
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError(
        {
          type: "about:blank",
          title: `The server answered ${String(response.status)}`,
        },
        response,
      )
    );
  return response;
}

/** Creates a resumable upload of `length` bytes (spec `resumable-uploads`); answers its URL. */
export async function createUpload(
  api: ApiAccess,
  length: number,
  blake3: string | null,
  signal: AbortSignal,
): Promise<string> {
  return (await startUpload(api, length, blake3, signal)).location;
}

/** A keyed retry may already have completed even if the last PATCH reply was lost. */
export async function startUpload(
  api: ApiAccess,
  length: number,
  blake3: string | null,
  signal: AbortSignal,
  key?: string,
) {
  // eslint-disable-next-line stube/generated-client -- the upload protocol answers in headers
  const response = await send(api, "/api/v1/uploads", {
    method: "POST",
    headers: {
      "upload-complete": "?0",
      ...(key ? { "Idempotency-Key": key } : {}),
      "upload-length": String(length),
      ...(blake3 ? { "stube-blake3": blake3 } : {}),
    },
    signal,
  });
  const location = response.headers.get("location");
  if (!location) throw new Error("the upload has no location");
  const completion =
    key && response.headers.get("Upload-Complete") === "?1"
      ? ((await response.json()) as { blake3: string })
      : null;
  return { location, completion };
}

/** Appends `chunk` at `offset`; answers the new offset, or the blob's BLAKE3 once complete. */
export async function appendUpload(
  api: ApiAccess,
  location: string,
  offset: number,
  chunk: Blob,
  last: boolean,
  signal: AbortSignal,
): Promise<{ offset: number } | { blake3: string }> {
  const response = await send(api, location, {
    method: "PATCH",
    headers: {
      "content-type": "application/partial-upload",
      "upload-offset": String(offset),
      "upload-complete": last ? "?1" : "?0",
    },
    body: chunk,
    signal,
  });
  if (last && response.status === 201)
    return { blake3: ((await response.json()) as { blake3: string }).blake3 };
  return {
    offset: Number(
      response.headers.get("upload-offset") ?? offset + chunk.size,
    ),
  };
}

/** The bytes the server holds of an upload. */
export async function uploadOffset(
  api: ApiAccess,
  location: string,
  signal: AbortSignal,
): Promise<number> {
  const response = await send(api, location, { method: "HEAD", signal });
  return Number(response.headers.get("upload-offset") ?? 0);
}

export async function deleteUpload(
  api: ApiAccess,
  location: string,
): Promise<void> {
  await send(api, location, { method: "DELETE" });
}

export const INSUFFICIENT_STORAGE = "urn:stube:problem:insufficient-storage";

/** What an `insufficient-storage` problem means to the person, by the level its `scope` names. */
export function noSpaceMessage(problem: ProblemError): string {
  switch (problem.extensions["scope"]) {
    case "account":
      return "Your storage is full. Delete files for good or ask a household admin for more space.";
    // Deleting frees a household's space only once the server cleans up, so it is not offered.
    case "household":
      return "This household's storage is full. Ask a household admin for more space.";
    case "instance":
      return "The server is out of space. Ask whoever runs it to make room.";
    default:
      return "There is no space left for this upload. Ask a household admin.";
  }
}
const MISMATCHING_OFFSET =
  "https://iana.org/assignments/http-problem-types#mismatching-upload-offset";

/** A broken connection or a server error that a later request may not meet. */
export const transient = (error: unknown): boolean =>
  !(error instanceof ProblemError) ||
  error.status === 408 ||
  error.status === 429 ||
  (error.status >= 500 && error.type !== INSUFFICIENT_STORAGE);

const sleep = (ms: number, signal: AbortSignal): Promise<void> =>
  new Promise((resolve, reject) => {
    const abort = (): void => {
      clearTimeout(timer);
      reject(signal.reason as Error);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, ms);
    signal.addEventListener("abort", abort, { once: true });
  });

export interface AppendOptions {
  readonly file: Blob;
  /** The URL `createUpload` answered. */
  readonly location: string;
  /** The bytes the server holds already. */
  readonly offset: number;
  /** Bytes per append. */
  readonly chunkSize: number;
  /** Setbacks in a row before giving up. */
  readonly retries: number;
  /** Milliseconds to wait before attempt `attempt`. */
  readonly retryDelay: (attempt: number) => number;
  readonly signal: AbortSignal;
  /** The bytes the server holds, each time they are known again. */
  readonly onOffset: (offset: number) => void;
  /** The server no longer has the upload: its URL is of no use to a retry. */
  readonly onGone: () => void;
}

/**
 * Appends the rest of `file` to its upload; answers the blob's BLAKE3. After a break, a transient
 * server error or a mismatching offset it goes on from the offset the server holds; any other
 * problem is final.
 */
export async function appendAll(
  api: ApiAccess,
  options: AppendOptions,
): Promise<string> {
  const { file, location, signal, onOffset } = options;
  // Read through a call: it changes while a request is awaited.
  const aborted = (): boolean => signal.aborted;
  let sent = options.offset;
  const holds = (offset: number): void => {
    sent = offset;
    onOffset(offset);
  };
  let setbacks = 0;
  for (;;) {
    signal.throwIfAborted();
    const end = Math.min(sent + options.chunkSize, file.size);
    try {
      const result = await appendUpload(
        api,
        location,
        sent,
        file.slice(sent, end),
        end === file.size,
        signal,
      );
      setbacks = 0;
      if ("blake3" in result) {
        holds(file.size);
        return result.blake3;
      }
      holds(result.offset);
    } catch (error) {
      setbacks += 1;
      if (aborted() || setbacks > options.retries) throw error;
      try {
        // A mismatch names the offset to go on from; without a usable one the server is asked.
        const mismatch =
          error instanceof ProblemError && error.type === MISMATCHING_OFFSET;
        const expected = mismatch
          ? error.extensions["expected-offset"]
          : undefined;
        if (
          typeof expected === "number" &&
          Number.isSafeInteger(expected) &&
          expected >= 0 &&
          expected <= file.size
        ) {
          holds(expected);
          continue;
        }
        if (!mismatch && !transient(error)) throw error;
        await sleep(options.retryDelay(setbacks), signal);
        try {
          holds(await uploadOffset(api, location, signal));
        } catch (failed) {
          // Still down: the next append tries again from where it was.
          if (aborted() || !transient(failed)) throw failed;
        }
      } catch (fatal) {
        if (fatal instanceof ProblemError && fatal.status === 404)
          options.onGone();
        throw fatal;
      }
    }
  }
}
