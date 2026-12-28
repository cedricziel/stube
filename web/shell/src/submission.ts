import { uuidv7 } from "./context/uuid.ts";

export class ClosedRequest extends Error {}
export class RejectedFile extends Error {}
export class FullRequest extends Error {}
export class BusyRequest extends Error {}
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

export async function redeemSubmission(
  secret: string,
  send: typeof fetch,
  password?: string,
): Promise<(file: File) => Promise<void>> {
  let link = await credential(secret, send, password);
  const keys = new WeakMap<File, string>();
  return async (file) => {
    const key = keys.get(file) ?? JSON.stringify(uuidv7());
    keys.set(file, key);
    const upload = () =>
      send(link.submission_url + "?name=" + encodeURIComponent(file.name), {
        ...options,
        headers: {
          authorization: "Bearer " + link.access_token,
          "idempotency-key": key,
          "content-type": "application/octet-stream",
        },
        body: file,
      });
    let result = await upload();
    if (result.status === 401) {
      link = await credential(secret, send, password);
      result = await upload();
    }
    if (result.status === 401 || result.status === 404)
      throw new ClosedRequest();
    if (result.status === 507) throw new FullRequest();
    if (result.status === 429) throw new BusyRequest();
    if ([400, 413, 422].includes(result.status)) throw new RejectedFile();
    if (result.status !== 204) throw new Error();
  };
}
