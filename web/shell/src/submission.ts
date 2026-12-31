import { uuidv7 } from "./context/uuid.ts";
import {
  BusyRequest,
  ClosedRequest,
  type Grant,
  options,
  PasswordRequired,
  redeem,
} from "./share/redeem.ts";

export { BusyRequest, ClosedRequest, PasswordRequired };

export class RejectedFile extends Error {}
export class FullRequest extends Error {}
/** The server cannot store anything now. The file is not lost: it can be sent later. */
export class AwayRequest extends Error {}
/** A view link was redeemed: nothing is sent to it. */
export class ViewLink extends ClosedRequest {
  readonly grant: Grant;
  constructor(grant: Grant) {
    super();
    this.grant = grant;
  }
}

async function isAway(result: Response): Promise<boolean> {
  if (result.status !== 503) return false;
  const problem: unknown = await result.json().catch(() => null);
  return (
    typeof problem === "object" &&
    problem !== null &&
    "type" in problem &&
    problem.type === "urn:stube:problem:blobs:storage-unavailable"
  );
}

async function credential(
  secret: string,
  send: typeof fetch,
  password?: string,
) {
  const grant = await redeem(secret, send, password);
  const { access_token, submission_url } = grant;
  if (!submission_url) throw new ViewLink(grant);
  if (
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
    if (await isAway(result)) throw new AwayRequest();
    if (result.status !== 204) throw new Error();
  };
}
