import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { Browser, Page } from "playwright";
import { FILES_DIST, SESSION, SHELL_DIST, type Backend } from "./backend.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

export type Posted = { id: number; method: string; args: Record<string, unknown> };

export interface HostPageOptions {
  /** The app to open: the module itself, or another app of its bundle. */
  readonly app?: string;
  /** What the host page loads the module at; the module's own route. */
  readonly route?: string;
  /** The web contract version the host speaks. */
  readonly contractVersion?: string;
  /** The intent in the page's configuration; the app's page says only that a share is pending. */
  readonly intent?: Record<string, unknown>;
  /** Whether the host offers `ctx.objects.saveText`; default true, as Hub on a phone. */
  readonly saveText?: boolean;
  /** The `session.locale` of the page. */
  readonly locale?: string;
}

/** The page `HostPage.render` builds for the real shell import map and the real Files bundle. */
export function filesHostPage(options: HostPageOptions = {}): string {
  const importMap = (JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as { imports: Record<string, string> }).imports;
  const bundle = JSON.parse(readFileSync(join(FILES_DIST, "stube-bundle.json"), "utf8")) as {
    contract: string;
    entry: string;
    css: string[];
  };
  const at = (file: string): string => `/ui/modules/files/${file}`;
  return renderHostPage({
    bridge: hostScript(),
    importMap,
    config: {
      contractVersion: options.contractVersion ?? "1.6.0",
      folderArchives: true,
      ...(options.saveText === false ? {} : { saveText: true }),
      module: { id: options.app ?? "files", version: "0.1.0" },
      bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
      route: options.route ?? "/",
      ...(options.locale ? { locale: options.locale } : {}),
      ...(options.intent ? { intent: options.intent } : {}),
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
}

/** What the app answers to a bridge call: its `result` or its `error`. */
export type Reply = { result: unknown } | { error: { code: string; message: string } };

/** Answers a bridge call itself, or leaves it to the default answer. */
export type AppAnswers = (message: Posted, posted: readonly Posted[]) => Reply | undefined;

const UNAVAILABLE = new Set(["events.subscribe", "objects.open", "objects.resolve", "progress", "dnd.offer"]);

/**
 * Opens the host page the way the app does: a `StubeBridge` channel that verifies the synthetic
 * session and answers a service the app lacks as `unavailable`. `answers` speaks first for the calls
 * a test models, such as the handoff of uploads. Returns the page and what it posted.
 */
export async function openFilesHost(
  browser: Browser,
  backend: Backend,
  size: { width: number; height: number; hasTouch?: boolean; timezoneId?: string },
  answers?: AppAnswers,
): Promise<{ page: Page; posted: Posted[]; errors: string[] }> {
  const page = await browser.newPage({ viewport: { width: size.width, height: size.height }, hasTouch: size.hasTouch ?? false, ...(size.timezoneId ? { timezoneId: size.timezoneId } : {}) });
  const posted: Posted[] = [];
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.exposeFunction("__stubeOut", (raw: string) => {
    const message = JSON.parse(raw) as Posted;
    posted.push(message);
    const verified =
      message.args["accountId"] === SESSION.account_id && message.args["householdId"] === SESSION.household_id;
    const reply = answers?.(message, posted.slice(0, -1)) ?? (UNAVAILABLE.has(message.method)
      ? { error: { code: "unavailable", message: "no" } }
      : message.method === "session.verify"
        ? verified
          ? { result: { verified: true } }
          : { error: { code: "session-mismatch", message: "no" } }
        : { result: null });
    return { id: message.id, reply };
  });
  await page.addInitScript(() => {
    // Keep delivery in the document that sent the request. Closing it also drops any late reply.
    (window as any).StubeBridge = {
      async postMessage(raw: string) {
        const { id, reply } = await (window as any).__stubeOut(raw);
        (window as any).__stubeBridgeReply(id, reply);
      },
    };
  });
  await page.goto(`${backend.origin}/__host`);
  return { page, posted, errors };
}

/** A toolbar action of Files, which a narrow window keeps under "More". */
export async function toolbar(page: Page, label: string): Promise<void> {
  const more = page.getByRole("button", { name: "More", exact: true });
  const direct = page.getByRole("button", { name: label, exact: true });
  await more.or(direct).first().waitFor();
  if (await more.isVisible()) {
    await more.click();
    await page.getByRole("menuitem", { name: label, exact: true }).click();
  } else await direct.click();
}
