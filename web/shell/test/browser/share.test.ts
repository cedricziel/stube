import { mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { axeViolations } from "../../../packages/ui/test/axe.ts";
import GuestPage from "../../src/GuestPage.svelte";

const FOLDER = "stube:fixture:folder:0190aa00-0000-7000-8000-000000000001";
const granted = {
  access_token: "bearer",
  token_type: "Bearer",
  expires_in: 600,
  object: FOLDER,
  role: "viewer",
};

/** A module that shows what it was opened with and names a view inside it. */
const FIXTURE = `
export function mount(el, ctx) {
  ctx.window.setTitle("Summer party");
  const show = () => {
    el.textContent = [ctx.session.kind, ctx.session.role, ctx.intent.objects[0].id, ctx.route.path].join(" ");
    const open = document.createElement("button");
    open.textContent = "Open inside";
    open.onclick = () => {
      ctx.navigate("/folder/inside");
      ctx.window.setTitle("Speeches");
      el.append(" opened");
    };
    const save = document.createElement("button");
    save.textContent = "Save";
    save.onclick = () => ctx.toast("The browser takes care of it.");
    el.append(open, save);
  };
  show();
  return { unmount() { el.textContent = ""; } };
}`;

interface Sent {
  readonly path: string;
  readonly init: RequestInit;
}

/** The page over `send`, taken down after `check`. */
async function withPage(
  send: (sent: Sent) => Response | Promise<Response>,
  check: (target: HTMLElement, sent: readonly Sent[]) => Promise<void>,
  secret = "secret",
) {
  const sent: Sent[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    sent.push({ path, init });
    return send({ path, init });
  });
  const target = document.createElement("div");
  document.body.append(target);
  const view = mount(GuestPage, { target, props: { initial: secret } });
  try {
    await check(target, sent);
  } finally {
    vi.unstubAllGlobals();
    await unmount(view);
    target.remove();
  }
}

/** The page's words, those of a module's shadow root included. */
function words(node: Node): string {
  if (node instanceof HTMLStyleElement) return "";
  if (node instanceof Text) return node.data;
  const inside = node instanceof Element ? node.shadowRoot : null;
  return [...(inside?.childNodes ?? []), ...node.childNodes]
    .map(words)
    .join(" ")
    .replace(/\s+/g, " ");
}

const says = (target: HTMLElement, text: string) =>
  vi.waitFor(() => {
    expect(words(target)).toContain(text);
  });

function find(node: ParentNode, name: string): HTMLButtonElement | undefined {
  for (const element of node.querySelectorAll("*")) {
    if (element instanceof HTMLButtonElement)
      if (element.textContent.trim() === name) return element;
    const inside = element.shadowRoot && find(element.shadowRoot, name);
    if (inside) return inside;
  }
  return undefined;
}

const button = (target: HTMLElement, name: string) =>
  vi.waitFor(() => {
    const found = find(target, name);
    if (!found) throw new Error(`No button ${name}`);
    return found;
  });

const fixture = (entry: string) =>
  Response.json({
    build: "1",
    bundle: {
      entry,
      css: [],
      contract: "^1",
      runtime: "bundled",
      windows: { multi: false },
      backgrounds: [],
      accepts: [],
    },
  });

it("password_link_mounts_fixture_module_in_link_mode", async () => {
  const entry = URL.createObjectURL(
    new Blob([FIXTURE], { type: "text/javascript" }),
  );
  await withPage(
    async ({ path, init }) => {
      if (path.endsWith("/redeem")) {
        const { password } = (await new Response(init.body).json()) as {
          password?: string;
        };
        return password
          ? Response.json(granted)
          : new Response(null, { status: 401 });
      }
      expect(path).toBe("/ui/link-entry/fixture");
      return fixture(entry);
    },
    async (target, sent) => {
      await says(target, "This link has a password.");
      const password = target.querySelector<HTMLInputElement>(
        "input[type=password]",
      );
      if (!password) throw new Error("Missing password input");
      password.value = "test";
      password.dispatchEvent(new Event("input", { bubbles: true }));
      target.querySelector("form")?.requestSubmit();
      await says(target, `link viewer ${FOLDER} /`);
      // share_page_has_no_violations
      expect(await axeViolations(target)).toEqual([]);
      (await button(target, "Open inside")).click();
      await says(target, "opened");
      expect(target.querySelector("h1")?.textContent).toBe("Summer party");
      // A signed-in visitor's session goes with none of it.
      expect(sent.map(({ init }) => init.credentials)).toEqual(
        sent.map(() => "omit"),
      );
    },
  );
  URL.revokeObjectURL(entry);
});

it("a_notice_covers_nothing_of_the_shared_view", async () => {
  await page.viewport(320, 640);
  const entry = URL.createObjectURL(
    new Blob([FIXTURE], { type: "text/javascript" }),
  );
  await withPage(
    ({ path }) =>
      path.endsWith("/redeem") ? Response.json(granted) : fixture(entry),
    async (target) => {
      const view = () =>
        target.querySelector("main")?.getBoundingClientRect().bottom ?? NaN;
      const save = await button(target, "Save");
      const before = view();
      save.click();
      save.click();
      await says(target, "The browser takes care of it.");
      const notices = target.querySelectorAll(".toast");
      expect(notices).toHaveLength(1);
      const notice = notices[0]?.getBoundingClientRect();
      expect(notice?.top).toBeGreaterThanOrEqual(view());
      expect(notice?.bottom).toBeLessThanOrEqual(640);
      (await button(target, "")).click();
      await vi.waitFor(() => {
        expect(view()).toBe(before);
      });
    },
  );
  URL.revokeObjectURL(entry);
  await page.viewport(1280, 720);
});

it("rate_limited_disables_form_until_retry_after", async () => {
  let asked = 0;
  await withPage(
    () =>
      ++asked === 1
        ? new Response(null, { status: 429, headers: { "retry-after": "1" } })
        : new Response(null, { status: 401 }),
    async (target) => {
      await says(target, "Too many tries. Try again in a minute.");
      const again = await button(target, "Try again");
      expect(again.disabled).toBe(true);
      expect(target.querySelector("form")).toBeNull();
      await vi.waitFor(
        () => {
          expect(again.disabled).toBe(false);
        },
        { timeout: 3000 },
      );
      again.click();
      await says(target, "This link has a password.");
    },
  );
});

it("not_found_shows_unavailable", async () => {
  await withPage(
    () => new Response(null, { status: 404 }),
    async (target) => {
      await says(target, "This link does not work");
      await says(target, "ask the person who sent it for a new one");
    },
  );
});

it("a link into an app without a page says it does not work", async () => {
  await withPage(
    ({ path }) =>
      path.endsWith("/redeem")
        ? Response.json(granted)
        : new Response(null, { status: 404 }),
    async (target) => {
      await says(target, "This link does not work");
      await says(target, "Ask the person who sent it to you for a new one.");
    },
  );
});

/** The secret left the address bar, so a reload arrives without it. */
it("a reloaded page asks to open the link again, not for a new one", async () => {
  await withPage(
    () => new Response(null, { status: 404 }),
    async (target, sent) => {
      await says(target, "Open your link again");
      await says(target, "Open it again from the message you got.");
      expect(words(target)).not.toContain("does not work");
      expect(words(target)).not.toContain("new one");
      expect(sent).toEqual([]);
    },
    "",
  );
});

/** A link to `FOLDER` whose module is the script at `entry`. */
function server(entry: string, grant: object = granted) {
  return ({ path }: Sent) =>
    path.endsWith("/redeem")
      ? Response.json(grant)
      : Response.json({
          build: "1",
          bundle: {
            entry,
            css: [],
            contract: "^1",
            runtime: "bundled",
            windows: { multi: false },
            backgrounds: [],
            accepts: [],
          },
        });
}

/** A script as a URL that still loads with a `?retry=` behind it. */
const script = (code: string) =>
  `data:text/javascript,${encodeURIComponent(code)}//`;

it("an app that did not load says to check the connection and loads again", async () => {
  const entry = script(`
    if (!globalThis.__weak) { globalThis.__weak = true; throw new Error("weak signal"); }
    export function mount(el) { el.textContent = "Loaded now"; return { unmount() {} }; }
  `);
  await withPage(server(entry), async (target) => {
    await says(target, "Check your connection, then try again.");
    expect(words(target)).not.toContain("Close window");
    (await button(target, "Try again")).click();
    await says(target, "Loaded now");
  });
});

it("offers to load an app again in German", async () => {
  const language = vi
    .spyOn(navigator, "language", "get")
    .mockReturnValue("de-DE");
  // Files speaks German, so the page around it does too.
  const object = FOLDER.replace("fixture", "files");
  const entry = script(`throw new Error("weak signal");`);
  try {
    await withPage(server(entry, { ...granted, object }), async (target) => {
      await says(target, "Das konnte nicht geladen werden");
      await button(target, "Noch einmal versuchen");
    });
  } finally {
    language.mockRestore();
  }
});

it("says it is loading until the app is there", async () => {
  const entry = script(`
    await new Promise((done) => { globalThis.__arrive = done; });
    export function mount(el) { el.textContent = "Arrived"; return { unmount() {} }; }
  `);
  await withPage(server(entry), async (target) => {
    const arrive = await vi.waitFor(() => {
      const found = (globalThis as { __arrive?: () => void }).__arrive;
      if (!found) throw new Error("not asked for yet");
      return found;
    });
    await says(target, "Opening your link…");
    arrive();
    await says(target, "Arrived");
    expect(words(target)).not.toContain("Opening your link…");
  });
});

it("a closed page stops renewing its link", async () => {
  const entry = script(`
    export function mount(el, ctx) { setTimeout(() => ctx.window.close()); return { unmount() {} }; }
  `);
  // Due for renewal a second after it was granted.
  await withPage(
    server(entry, { ...granted, expires_in: 61 }),
    async (target, sent) => {
      await says(target, "You can close this tab.");
      await new Promise((done) => setTimeout(done, 1500));
      expect(sent.filter(({ path }) => path.endsWith("/redeem"))).toHaveLength(
        1,
      );
    },
  );
});

it("counts a wait for too many tries down", async () => {
  await withPage(
    () => new Response(null, { status: 429, headers: { "retry-after": "61" } }),
    async (target) => {
      await says(target, "Try again in 2 minutes.");
      await vi.waitFor(
        () => {
          expect(words(target)).toContain("Try again in a minute.");
        },
        { timeout: 4000 },
      );
    },
  );
});
