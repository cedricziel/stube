/**
 * Redeeming a share link (design D27). The link's secret, its password and the access token
 * live in memory only: never in a cookie, in storage or in the address bar.
 */
export class ClosedRequest extends Error {}
export class PasswordRequired extends Error {}
/** Nothing is wrong: try again after `retryAfter` seconds. */
export class BusyRequest extends Error {
  readonly retryAfter: number | undefined;
  constructor(retryAfter?: number) {
    super();
    this.retryAfter = retryAfter;
  }
}

/** What every request of a link's page carries: no cookie, no referrer, no redirect. */
export const options = {
  method: "POST",
  credentials: "omit",
  redirect: "error",
  referrerPolicy: "no-referrer",
} as const;

export interface Grant {
  readonly access_token: string;
  /** Seconds the token still works. */
  readonly expires_in: number;
  /** The shared object's global id. */
  readonly object: string;
  readonly role: string;
  /** Where an upload link takes files. */
  readonly submission_url?: string;
}

const OBJECT =
  /^stube:[a-z][a-z0-9-]*:[a-z][a-z0-9_-]*:[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

export async function redeem(
  secret: string,
  send: typeof fetch,
  password?: string,
): Promise<Grant> {
  if (!secret) throw new ClosedRequest();
  const response = await send("/api/v1/share-links/redeem", {
    ...options,
    // Opening a link never waits for good.
    signal: AbortSignal.timeout(20_000),
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ token: secret, password }),
  });
  if (response.status === 401) throw new PasswordRequired();
  if (response.status === 404) throw new ClosedRequest();
  if (response.status === 429) {
    const after = Number(response.headers.get("retry-after"));
    throw new BusyRequest(after > 0 ? after : undefined);
  }
  if (!response.ok) throw new Error();
  const grant = (await response.json()) as Grant;
  if (!grant.submission_url && !OBJECT.test(grant.object))
    throw new ClosedRequest();
  return grant;
}

/** Renew this long before the token runs out. */
const EARLY = 60_000;
/** How long to wait after a renewal that may work next time. */
const AGAIN = 10_000;

/** Keeps a view link's access token fresh for as long as its page is open. */
export class LinkSession {
  #grant: Grant;
  #expires: number;
  #renewing: Promise<void> | undefined;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #over = false;
  /** When the last renewal was answered; 0 before the first. */
  #renewed = 0;
  readonly #again: () => Promise<Grant>;
  readonly #lost: () => void;

  /** `lost` runs once, when the link stopped working. */
  constructor(first: Grant, again: () => Promise<Grant>, lost: () => void) {
    this.#grant = first;
    this.#again = again;
    this.#lost = lost;
    this.#expires = Date.now() + first.expires_in * 1000;
    this.#schedule(first.expires_in * 1000 - EARLY);
  }

  get grant(): Grant {
    return this.#grant;
  }

  /** The token to send now. */
  async token(): Promise<string> {
    if (Date.now() >= this.#expires - EARLY) await this.#renew();
    return this.#grant.access_token;
  }

  /** A request was refused: ask at once whether the link still works. */
  async refused(): Promise<void> {
    if (Date.now() - this.#renewed >= AGAIN) await this.#renew();
  }

  stop(): void {
    this.#over = true;
    clearTimeout(this.#timer);
  }

  #schedule(delay: number): void {
    clearTimeout(this.#timer);
    if (!this.#over)
      this.#timer = setTimeout(() => void this.#renew(), Math.max(delay, 0));
  }

  #renew(): Promise<void> {
    if (this.#over) return Promise.resolve();
    this.#renewing ??= this.#again()
      .then(
        (grant) => {
          this.#grant = grant;
          this.#renewed = Date.now();
          this.#expires = Date.now() + grant.expires_in * 1000;
          this.#schedule(grant.expires_in * 1000 - EARLY);
        },
        (error: unknown) => {
          const gone =
            error instanceof ClosedRequest || error instanceof PasswordRequired;
          if (!gone && Date.now() < this.#expires) this.#schedule(AGAIN);
          else {
            this.stop();
            this.#lost();
          }
        },
      )
      .finally(() => {
        this.#renewing = undefined;
      });
    return this.#renewing;
  }
}
