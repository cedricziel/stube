import { mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import GuestPage from "../../src/GuestPage.svelte";

const PHOTO = "stube:photos:asset:0190aa00-0000-7000-8000-000000000051";
const PLUGIN = "stube:recipes:book:0190aa00-0000-7000-8000-000000000071";
const FOLDER = "stube:files:folder:0190aa00-0000-7000-8000-000000000001";
const FILE = "stube:files:file:0190aa00-0000-7000-8000-000000000002";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.documentElement.lang = "en";
});

const entry = `data:text/javascript,${encodeURIComponent(
  `export function mount(el) { el.textContent = "mounted"; return { unmount() {} }; }`,
)}//`;
const moduleEntry = () =>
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
const granted = (object: string) =>
  Response.json({
    access_token: "bearer",
    token_type: "Bearer",
    expires_in: 600,
    object,
    role: "viewer",
  });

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

async function page(
  language: string,
  send: (path: string, init: RequestInit) => Response | Promise<Response>,
  check: (
    says: (text: string, lang: string) => Promise<void>,
    target: HTMLElement,
  ) => Promise<void>,
) {
  vi.spyOn(navigator, "language", "get").mockReturnValue(language);
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) =>
    send(path, init),
  );
  const target = document.createElement("div");
  document.body.append(target);
  const view = mount(GuestPage, { target, props: { initial: "secret" } });
  try {
    await check(
      (text, lang) =>
        vi.waitFor(() => {
          expect(words(target)).toContain(text);
          expect(document.documentElement.lang).toBe(lang);
        }),
      target,
    );
  } finally {
    await unmount(view);
    target.remove();
  }
}

const linkTo = (object: string) => (path: string) =>
  path.endsWith("/redeem") ? granted(object) : moduleEntry();

it("a shared photo's frame is German for a German browser", async () => {
  await page("de-DE", linkTo(PHOTO), async (says, target) => {
    await says("Jemand hat das mit dir geteilt.", "de");
    await says("mounted", "de");
    expect(words(target)).not.toMatch(/shared|Opening|download/i);
    expect(target.querySelector("section[aria-live]")?.ariaLabel).toBe(
      "Hinweise",
    );
  });
});

it.each([
  ["de-DE", "de", "Jemand hat das mit dir geteilt."],
  ["en-GB", "en", "Somebody shared this with you."],
])(
  "a photo that is gone is not called shared (%s)",
  async (language, lang, shared) => {
    const asks = `data:text/javascript,${encodeURIComponent(
      `export function mount(el, ctx) {
        void ctx.api.fetch("/api/photos/v1/assets/" + ctx.intent.objects[0].id.split(":")[3])
          .then((answer) => { el.textContent = "answer " + answer.status; });
        return { unmount() {} };
      }`,
    )}//`;
    const send = async (path: string) => {
      if (path.startsWith("/api/photos/"))
        return new Response(null, { status: 404 });
      if (path.endsWith("/redeem")) return granted(PHOTO);
      const entry = (await moduleEntry().json()) as { bundle: object };
      return Response.json({
        ...entry,
        bundle: { ...entry.bundle, entry: asks },
      });
    };
    await page(language, send, async (says, target) => {
      await says("answer 404", lang);
      await vi.waitFor(() => {
        expect(words(target)).not.toContain(shared);
      });
    });
  },
);

it("a shared photo's frame promises no download it cannot keep", async () => {
  await page("en-GB", linkTo(PHOTO), async (says, target) => {
    await says("Somebody shared this with you.", "en");
    expect(words(target)).not.toContain("download");
  });
});

it.each([
  [FOLDER, "Du kannst es ansehen und herunterladen."],
  // A PDF or a letter is not shown to a guest, so a file promises its download only.
  [FILE, "Du kannst es herunterladen."],
])(
  "the frame around %s is German for a German browser",
  async (object, offer) => {
    await page("de-DE", linkTo(object), async (says, target) => {
      await says(`Jemand hat das mit dir geteilt. ${offer}`, "de");
      await says("mounted", "de");
      expect(words(target)).not.toMatch(/shared|Opening|You can/i);
    });
  },
);

it("content in English only keeps the English frame", async () => {
  await page("de-DE", linkTo(PLUGIN), async (says) => {
    await says(
      "Somebody shared this with you. You can look and download.",
      "en",
    );
  });
});

it("the password page follows the browser", async () => {
  await page(
    "de-AT",
    () => new Response(null, { status: 401 }),
    async (says, target) => {
      await says("Passwort erforderlich", "de");
      await says("Dieser Link ist mit einem Passwort geschützt.", "de");
      target.querySelector("form")?.requestSubmit();
      const field = target.querySelector<HTMLInputElement>(
        "input[type=password]",
      );
      if (!field) throw new Error("Missing password input");
      field.value = "wrong";
      field.dispatchEvent(new Event("input", { bubbles: true }));
      target.querySelector("form")?.requestSubmit();
      await says("Das Passwort stimmt nicht. Versuche es noch einmal.", "de");
    },
  );
});

it("an unknown link follows the browser", async () => {
  await page(
    "de",
    () => new Response(null, { status: 404 }),
    async (says) => {
      await says("Dieser Link funktioniert nicht", "de");
      await says(
        "bitte die Person, die ihn geschickt hat, um einen neuen",
        "de",
      );
    },
  );
});

it("an ended link follows the browser, whatever it led to", async () => {
  await page(
    "de",
    (path) =>
      path.endsWith("/redeem")
        ? granted(FOLDER)
        : new Response(null, { status: 404 }),
    async (says) => {
      await says("Dieser Link funktioniert nicht", "de");
      await says(
        "Bitte die Person, die ihn geschickt hat, um einen neuen.",
        "de",
      );
    },
  );
});

it("a browser in another language gets English", async () => {
  await page(
    "fr-FR",
    () => new Response(null, { status: 404 }),
    async (says) => {
      await says("This link does not work", "en");
    },
  );
});
