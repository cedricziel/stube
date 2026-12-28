import { uuidv7 } from "./context/uuid.ts";

export class ClosedRequest extends Error {}
export class RejectedFile extends Error {}
export class FullRequest extends Error {}
/** Nothing is wrong with the file: try it again after `retryAfter` seconds. */
export class BusyRequest extends Error {
  readonly retryAfter: number | undefined;
  constructor(retryAfter?: number) {
    super();
    this.retryAfter = retryAfter;
  }
}
export class PasswordRequired extends Error {}

const options = {
  method: "POST",
  credentials: "omit",
  redirect: "error",
  referrerPolicy: "no-referrer",
} as const;

async function credential(
  secret: string,
  send: typeof fetch,
  password?: string,
) {
  if (!secret) throw new ClosedRequest();
  const response = await send("/api/v1/share-links/redeem", {
    ...options,
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ token: secret, password }),
  });
  if (response.status === 401) throw new PasswordRequired();
  if (response.status === 404) throw new ClosedRequest();
  if (response.status === 429) throw new BusyRequest();
  if (!response.ok) throw new Error();
  const { access_token, submission_url } = (await response.json()) as {
    access_token: string;
    submission_url?: string;
  };
  if (
    !submission_url ||
    !/^\/api\/[a-z][a-z0-9-]*\/v1\/submissions\/[0-9a-f-]{36}$/.test(
      submission_url,
    )
  )
    throw new ClosedRequest();
  return { access_token, submission_url };
}

/** Posts a file, telling `progress` how many of its bytes have left. */
export type Upload = (
  url: string,
  init: RequestInit & { headers: Record<string, string>; body: File },
  progress: (loaded: number) => void,
) => Promise<Response>;

/** A bearer lasts ten minutes, and a refused large file may not be answered. */
const BEARER_AGE = 8 * 60_000;

export async function redeemSubmission(
  secret: string,
  send: typeof fetch,
  password?: string,
  post: Upload = send,
): Promise<(file: File, progress?: (loaded: number) => void) => Promise<void>> {
  let redeemed = Date.now();
  let link = await credential(secret, send, password);
  const renew = async () => {
    link = await credential(secret, send, password);
    redeemed = Date.now();
  };
  const keys = new WeakMap<File, string>();
  return async (file, progress = () => undefined) => {
    if (Date.now() - redeemed > BEARER_AGE) await renew();
    const key = keys.get(file) ?? JSON.stringify(uuidv7());
    keys.set(file, key);
    const upload = () =>
      post(
        link.submission_url + "?name=" + encodeURIComponent(file.name),
        {
          ...options,
          headers: {
            authorization: "Bearer " + link.access_token,
            "idempotency-key": key,
            "content-type": "application/octet-stream",
          },
          body: file,
        },
        progress,
      );
    let result = await upload();
    if (result.status === 401) {
      await renew();
      result = await upload();
    }
    if (result.status === 401 || result.status === 404)
      throw new ClosedRequest();
    if (result.status === 507) throw new FullRequest();
    // 409: the first try of this file is still arriving, or the folder is locked.
    if (result.status === 429 || result.status === 409) {
      const wait = result.headers.get("retry-after");
      throw new BusyRequest(wait ? Number(wait) : undefined);
    }
    if ([400, 413, 422].includes(result.status)) throw new RejectedFile();
    if (result.status !== 204) throw new Error();
  };
}
