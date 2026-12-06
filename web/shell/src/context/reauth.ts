/**
 * Re-authentication without losing the desktop (design D16, "Step-up, admin and scope"): a
 * dialog, then `/bff/login` in a popup that reports back on `BroadcastChannel("stube-bff")`.
 * Without a popup the shell saves the desktop and signs in by redirect.
 */

export type ReauthPurpose = "step_up" | "admin" | "scope";

/**
 * A question the re-authentication dialog shows. `answer` runs inside the click, so the popup may
 * open, and only its first call counts.
 */
export interface ReauthRequest {
  readonly purpose: ReauthPurpose;
  /** The app's display name, for `scope`. */
  readonly app?: string | undefined;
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
  /** `window.open`; null when the browser blocked the popup. */
  openPopup(url: string): { readonly closed: boolean } | null;
  channel(name: string): Channel;
  saveDesktop(): Promise<void>;
  assign(url: string): void;
  /** The current deep link, the redirect's return target. */
  deepLink(): string;
  /** How often to check whether the person closed the popup. */
  readonly pollMs?: number;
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
      let poll: ReturnType<typeof setInterval> | undefined;
      let grace: ReturnType<typeof setTimeout> | undefined;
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
        poll = setInterval(() => {
          if (!popup.closed || grace) return;
          // The success message may arrive just before the popup closes.
          grace = setTimeout(() => {
            resolve(false);
          }, env.pollMs ?? 500);
        }, env.pollMs ?? 500);
      }).finally(() => {
        clearInterval(poll);
        clearTimeout(grace);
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
