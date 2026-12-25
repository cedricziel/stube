/**
 * Re-authentication without losing the desktop (design D16, "Step-up, admin and scope"): a
 * dialog, then `/bff/login` in a popup that reports back on `BroadcastChannel("stube-bff")`.
 * Without a popup the shell saves the desktop and signs in by redirect.
 */

export type ReauthPurpose = "step_up" | "admin" | "scope";

/**
 * A question the re-authentication dialog shows. While `waiting`, the sign-in window is open or
 * was closed, and the only answer is to cancel. `answer` runs inside the click, so the popup may
 * open, and only its first call counts.
 */
export interface ReauthRequest {
  readonly purpose: ReauthPurpose;
  /** The app's display name, for `scope`. */
  readonly app?: string | undefined;
  readonly waiting?: boolean | undefined;
  answer(ok: boolean): void;
}

/** Asks again for a sign-in; true once it succeeded, so the caller can retry. */
export type Reauth = (
  purpose: ReauthPurpose,
  module?: string,
) => Promise<boolean>;

interface Channel {
  addEventListener(type: "message", cb: (event: MessageEvent) => void): void;
  close(): void;
}

export interface ReauthEnv {
  /** Shows the "Confirm it's you" dialog; false when the person cancels. */
  confirm(purpose: ReauthPurpose, module?: string): Promise<boolean>;
  /**
   * Says that Stube still waits for the sign-in window and offers to `cancel`; returns what takes
   * the offer away again.
   */
  waiting(
    purpose: ReauthPurpose,
    module: string | undefined,
    cancel: () => void,
  ): () => void;
  /**
   * `window.open`; null when the browser blocked the popup. `closed` is also true for an open
   * popup that a `Cross-Origin-Opener-Policy`, the shell's or a sign-in provider's, cut off.
   */
  openPopup(url: string): { readonly closed: boolean } | null;
  channel(name: string): Channel;
  saveDesktop(): Promise<void>;
  assign(url: string): void;
  /** The current deep link, the redirect's return target. */
  deepLink(): string;
  /** Calls `cb` whenever the person comes back to this window; returns the unsubscriber. */
  onFocus(cb: () => void): () => void;
  /** How long after coming back the popup's answer may take before the person is asked. */
  readonly graceMs?: number;
}

const loginUrl = (mode: "popup" | "redirect", purpose: ReauthPurpose) =>
  `/bff/login?mode=${mode}&purpose=${purpose}`;

export function createReauth(env: ReauthEnv): Reauth {
  // Several requests failing together share one dialog and popup per purpose.
  const pending = new Map<ReauthPurpose, Promise<boolean>>();

  async function run(purpose: ReauthPurpose, module?: string) {
    if (!(await env.confirm(purpose, module))) return false;
    const channel = env.channel("stube-bff");
    try {
      const popup = env.openPopup(loginUrl("popup", purpose));
      if (!popup) {
        await env.saveDesktop();
        env.assign(
          `${loginUrl("redirect", purpose)}&return_to=${encodeURIComponent(env.deepLink())}`,
        );
        // The page is leaving; the request stays pending instead of failing visibly.
        return await new Promise<boolean>(() => undefined);
      }
      let unfocus: (() => void) | undefined;
      let grace: ReturnType<typeof setTimeout> | undefined;
      let hide: (() => void) | undefined;
      return await new Promise<boolean>((resolve) => {
        channel.addEventListener("message", ({ data }) => {
          const message = data as {
            type?: unknown;
            purpose?: unknown;
            ok?: unknown;
          } | null;
          if (message?.type === "stube-bff" && message.purpose === purpose)
            resolve(message.ok === true);
        });
        // `closed` does not tell a closed popup from one that was cut off and may still
        // succeed, so only the person can say that they gave up.
        unfocus = env.onFocus(() => {
          if (!popup.closed || grace) return;
          // The success message may arrive just before the popup closes.
          grace = setTimeout(() => {
            hide = env.waiting(purpose, module, () => {
              resolve(false);
            });
          }, env.graceMs ?? 500);
        });
      }).finally(() => {
        unfocus?.();
        clearTimeout(grace);
        hide?.();
      });
    } finally {
      channel.close();
    }
  }

  return (purpose, module) => {
    let running = pending.get(purpose);
    if (!running) {
      running = run(purpose, module).finally(() => pending.delete(purpose));
      pending.set(purpose, running);
    }
    return running;
  };
}
