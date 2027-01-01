import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import type { Mount } from "../src/api.ts";
import { mount as mountShown, unmount } from "svelte";
import App from "../src/App.svelte";
import { texts as formal } from "../src/texts/de-formal.ts";
import { mount } from "./mount.ts";
import WithTexts from "./WithTexts.svelte";
import { axeViolations } from "./axe.ts";
import {
  FAMILY,
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  mountItem,
  node,
  problem,
} from "./fixtures.ts";

const LIST = "GET /api/files/v1/mounts";
const OFFERS = "GET /api/files/v1/mounts/available";
const ATTACH = "POST /api/files/v1/mounts";
const MEDIA = node(folderId(20), "Media", { origin: "external" });
const ROOT = node(FAMILY, "");
const NOT_READY = "urn:stube:problem:files:mount-not-ready";
const ID = mountItem({ folder: MEDIA.id }).id;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(
  mounts: () => readonly Mount[],
  {
    offers = [] as string[],
    api = {},
    role = "admin",
    seen = true,
    german = false,
  } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: "/mounts",
    session: { role, ...(german ? { locale: "de-x-formal" } : {}) },
    api: {
      ...SPACES,
      ...folder(ROOT, []),
      ...folder(node(HOME, ""), []),
      [LIST]: () => Response.json({ items: mounts() }),
      [OFFERS]: () =>
        Response.json({
          items: offers.map((config_id) => ({
            config_id,
            label: config_id === "added-1" ? "Films of 2019" : config_id,
            attached: mounts().some((each) => each.config_id === config_id),
          })),
        }),
      ...(seen ? folder(MEDIA, [], [ROOT]) : {}),
      ...api,
    },
  });
  if (german) {
    const app = mountShown(WithTexts, {
      target: el,
      props: { texts: formal, shows: App as never, given: { ctx } },
    });
    cleanup.push(() => unmount(app));
    return { el, ctx };
  }
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const text = (el: Element): string =>
  el.textContent.replace(/\s+/g, " ").trim();
const button = (name: string): Promise<HTMLButtonElement> =>
  waitFor(() => {
    const found = [...document.body.querySelectorAll("button")].find(
      (each) => (each.getAttribute("aria-label") ?? text(each)) === name,
    );
    if (!found) throw new Error(`no button ${name}`);
    return found;
  });
/** Chooses the space `name` in the dialog, not in the sidebar. */
const choose = async (name: string): Promise<void> => {
  fireEvent.click(
    await waitFor(() => {
      const found = [...document.body.querySelectorAll("[data-dest]")].find(
        (each) => text(each) === name,
      );
      if (!found) throw new Error(`no destination ${name}`);
      return found;
    }),
  );
};
function inside<K extends "input" | "form">(
  el: Element,
  selector: K,
): HTMLElementTagNameMap[K];
function inside(el: Element, selector: string): HTMLElement;
function inside(el: Element, selector: string): HTMLElement {
  const found = el.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
}
const card = (el: HTMLElement): Promise<HTMLElement> =>
  waitFor(() => {
    const found = el.querySelector<HTMLElement>("[data-mount]");
    if (!found) throw new Error("no attached folder");
    return found;
  });

it("attaches an offered folder with a name and a place", async () => {
  let mounts: readonly Mount[] = [];
  let sent: unknown;
  const { el, ctx } = open(() => mounts, {
    offers: ["media-disk"],
    api: {
      [ATTACH]: async (request: Request) => {
        sent = await request.json();
        mounts = [
          mountItem({
            config_id: "media-disk",
            folder: MEDIA.id,
            state: "scanning",
            entries: 12,
            last_scan_at: null,
          }),
        ];
        return Response.json(mounts[0], { status: 201 });
      },
    },
  });
  fireEvent.click(await button("Attach: Media disk"));
  const attach = await button("Attach");
  expect(attach.disabled, "a place comes first").toBe(true);
  const dialog = attach.closest("dialog") as HTMLElement;
  expect(await axeViolations(dialog)).toEqual([]);
  await choose("Family");
  await waitFor(() => {
    expect(text(dialog)).toContain(
      "Everyone who can open Family sees these files.",
    );
  });
  const name = inside(dialog, "input");
  expect(name.value).toBe("Media disk");
  fireEvent.input(name, { target: { value: "Media" } });
  fireEvent.submit(inside(dialog, "form"));

  const shown = await card(el);
  expect(sent).toEqual({
    config_id: "media-disk",
    parent: FAMILY,
    name: "Media",
  });
  expect(text(shown)).toContain("In Family");
  expect(text(shown)).toContain("Scanning · 12 items so far");
  expect(el.querySelector("[data-offer]")).toBeNull();
  expect(ctx.calls.toast.at(-1)?.message).toContain("Media is attached");
});

it("sends an unanswered attach again as the same request", async () => {
  const keys: (string | null)[] = [];
  open(() => [], {
    offers: ["media"],
    api: {
      [ATTACH]: (request: Request) => {
        keys.push(request.headers.get("idempotency-key"));
        return keys.length === 1
          ? problem(503, "urn:stube:problem:unavailable")
          : problem(409, "urn:stube:problem:files:name-conflict");
      },
    },
  });
  fireEvent.click(await button("Attach: Media"));
  await choose("Family");
  const attach = await button("Attach");
  await waitFor(() => {
    expect(attach.disabled).toBe(false);
  });
  const form = inside(document.body, "dialog form");
  fireEvent.submit(form);
  await waitFor(() => {
    expect(form.querySelector("[role=alert]")).not.toBeNull();
  });
  fireEvent.submit(form);
  await waitFor(() => {
    expect(text(form)).toContain(
      "Family already has something with this name.",
    );
  });
  expect(keys[0]).toBeTruthy();
  expect(keys[1]).toBe(keys[0]);
  fireEvent.submit(form);
  await waitFor(() => {
    expect(keys).toHaveLength(3);
  });
  expect(keys[2], "an answered request is over").not.toBe(keys[0]);
});

it("shows how a folder is doing and opens it", async () => {
  const { el, ctx } = open(() => [
    mountItem({
      folder: MEDIA.id,
      last_scan: {
        skipped_symlinks: 3,
        skipped_special: 0,
        skipped_other_filesystems: 0,
        skipped_invalid_names: 1,
        skipped_too_deep: 0,
      },
    }),
  ]);
  const shown = await card(el);
  expect(text(shown)).toContain("1,204 items · Scanned Dec 2, 2026");
  expect(text(shown)).toContain("Left out: 3 links and 1 unreadable name.");
  expect(await axeViolations(el)).toEqual([]);
  fireEvent.click(await button("Media"));
  expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${MEDIA.id}`);
});

it("lets Music read a folder, or stops it", async () => {
  let on = true;
  const sent: unknown[] = [];
  const { el, ctx } = open(
    () => [mountItem({ folder: MEDIA.id, background_reading: on })],
    {
      api: {
        [`PATCH /api/files/v1/mounts/${ID}`]: async (request: Request) => {
          const body = (await request.json()) as {
            background_reading: boolean;
          };
          sent.push(body);
          if (sent.length === 2)
            return problem(503, "urn:stube:problem:unavailable", "No answer");
          on = body.background_reading;
          return Response.json(
            mountItem({ folder: MEDIA.id, background_reading: on }),
          );
        },
      },
    },
  );
  const shown = await card(el);
  const control = inside(
    shown,
    "[role=switch]",
  ) as unknown as HTMLButtonElement;
  const state = (): string | null => control.getAttribute("aria-checked");
  expect(state()).toBe("true");
  expect(text(shown)).toContain("Read for Photos and Music");
  expect(await axeViolations(el)).toEqual([]);

  fireEvent.click(control);
  await waitFor(() => {
    expect([state(), control.disabled]).toEqual(["false", false]);
  });
  // A refused change shows what still holds.
  fireEvent.click(control);
  await waitFor(() => {
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "Reading Media was not changed: No answer",
    );
  });
  await waitFor(() => {
    expect([state(), control.disabled]).toEqual(["false", false]);
  });
  expect(sent).toEqual([
    { background_reading: false },
    { background_reading: true },
  ]);
});

it("leaves a folder that overlaps the server's own to the server admin", async () => {
  const { el } = open(() => [
    mountItem({
      folder: MEDIA.id,
      state: "unavailable",
      problem: "server_folder",
    }),
  ]);
  const shown = await card(el);
  expect(text(shown)).toContain(
    "The server admin has to choose another folder",
  );
  expect(text(shown)).not.toContain("Check again");
});

it.each([
  ["missing", "Connect it, then check again."],
  ["unreadable", "The server cannot read the folder."],
  ["empty", "it held 1,204 items"],
] as const)(
  "says what to do about a folder that is %s",
  async (reason, advice) => {
    const { el, ctx } = open(
      () => [
        mountItem({ folder: MEDIA.id, state: "unavailable", problem: reason }),
      ],
      {
        api: {
          [`POST /api/files/v1/mounts/${ID}/scan`]: () =>
            problem(409, NOT_READY),
        },
      },
    );
    const shown = await card(el);
    expect(text(shown)).toContain("Not available");
    expect(text(shown)).toContain(advice);
    fireEvent.click(await button("Check again: Media"));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "Media is still not available.",
      );
    });
  },
);

it("asks before it takes an empty folder for the real one", async () => {
  let sent: unknown;
  open(
    () => [
      mountItem({
        folder: MEDIA.id,
        state: "unavailable",
        problem: "empty",
        root_changed: true,
      }),
    ],
    {
      api: {
        [`POST /api/files/v1/mounts/${ID}/scan`]: async (request: Request) => {
          sent = await request.json();
          return Response.json({ job: "1" }, { status: 202 });
        },
      },
    },
  );
  fireEvent.click(await button("Use the empty folder: Media"));
  const confirm = await button("Use the empty folder");
  expect(sent).toBeUndefined();
  fireEvent.click(confirm);
  await waitFor(() => {
    expect(sent).toEqual({ accept_new_root: true });
  });
});

it("a scan asked for shows until it has started", async () => {
  let asked = 0;
  const { el } = open(() => [mountItem({ folder: MEDIA.id })], {
    api: {
      [`POST /api/files/v1/mounts/${ID}/scan`]: () => {
        asked += 1;
        return Response.json({ job: "1" }, { status: 202 });
      },
    },
  });
  fireEvent.click(await button("Scan again: Media"));
  await waitFor(async () => {
    expect(text(await card(el))).toContain("Scan starts soon");
  });
  expect(asked).toBe(1);
});

it("detaching says that the files stay and takes the folder away", async () => {
  let mounts: readonly Mount[] = [mountItem({ folder: MEDIA.id })];
  let keyed = false;
  const { el } = open(() => mounts, {
    offers: ["media"],
    api: {
      [`DELETE /api/files/v1/mounts/${ID}`]: (request: Request) => {
        keyed = request.headers.has("idempotency-key");
        mounts = [];
        return Response.json({ job: "1" }, { status: 202 });
      },
    },
  });
  fireEvent.click(await button("Detach: Media"));
  const confirm = await button("Detach");
  const dialog = confirm.closest("dialog") as HTMLElement;
  expect(text(dialog)).toContain("The files on the disk stay as they are.");
  expect(text(dialog)).toContain(
    "Favourites and places in albums are lost for these files",
  );
  expect(await axeViolations(dialog)).toEqual([]);
  fireEvent.click(confirm);
  await button("Attach: Media");
  expect(keyed, "the server requires a key").toBe(true);
  expect(el.querySelector("[data-mount]")).toBeNull();
});

it("a folder in a place the admin cannot open can still be managed", async () => {
  const { el } = open(() => [mountItem({ folder: MEDIA.id })], { seen: false });
  expect(text(await card(el))).toContain("In a place you cannot open");
  await button("Detach: Media");
});

it("the page offers no list or grid view, which it does not have", async () => {
  const { el } = open(() => [mountItem({ folder: MEDIA.id })]);
  await button("Scan again: Media");
  expect(el.querySelector('[aria-label="Search files"]')).not.toBeNull();
  expect(el.querySelector('[aria-label^="Show as"]')).toBeNull();
});

it("nothing offered says who offers folders", async () => {
  const { el } = open(() => []);
  await waitFor(() => {
    expect(text(el)).toContain(
      "once the server admin offers it to this household",
    );
  });
});

it("a member who opens the page sees no controls", async () => {
  const refused = () =>
    problem(403, "urn:stube:problem:forbidden", "Not allowed");
  const { el } = open(() => [], {
    role: "member",
    api: { [LIST]: refused, [OFFERS]: refused },
  });
  await waitFor(() => {
    expect(el.querySelector("[role=alert]")?.textContent).toContain(
      "Not allowed",
    );
  });
  expect(el.querySelector("[data-mount], [data-offer]")).toBeNull();
});

it("offers an added folder under the name the server admin gave it", async () => {
  open(() => [], { offers: ["added-1"] });
  fireEvent.click(await button("Attach: Films of 2019"));
  const dialog = (await button("Attach")).closest("dialog") as HTMLElement;
  expect(inside(dialog, "input").value).toBe("Films of 2019");
});

it("manages_the_folders_of_the_server_in_german", async () => {
  const { el, ctx } = open(
    () => [
      mountItem({
        folder: MEDIA.id,
        last_scan: {
          skipped_symlinks: 3,
          skipped_special: 0,
          skipped_other_filesystems: 0,
          skipped_invalid_names: 1,
          skipped_too_deep: 0,
        },
      }),
    ],
    {
      german: true,
      offers: ["films"],
      api: {
        [`PATCH /api/files/v1/mounts/${ID}`]: () => {
          throw new TypeError("Connection lost");
        },
        [`POST /api/files/v1/mounts/${ID}/scan`]: () =>
          problem(503, "urn:stube:problem:unavailable", "No answer"),
        [`DELETE /api/files/v1/mounts/${ID}`]: () =>
          problem(503, "urn:stube:problem:unavailable", "No answer"),
        [ATTACH]: () => problem(409, "urn:stube:problem:files:name-conflict"),
      },
    },
  );
  const said = async (message: string): Promise<void> => {
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(message);
    });
  };
  const shown = await card(el);
  expect(text(shown)).toContain("In „Family“");
  expect(text(shown)).toContain("1.204 Objekte · Eingelesen: 02.12.2026");
  expect(text(shown)).toContain(
    "Nicht dabei: 3 Verknüpfungen und 1 unlesbarer Name.",
  );
  expect(await axeViolations(el)).toEqual([]);

  fireEvent.click(inside(shown, "[role=switch]"));
  await said(
    "Das Lesen von „Media“ wurde nicht geändert. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
  );
  fireEvent.click(await button("Neu einlesen: „Media“"));
  await said("Der Server meldet: „No answer“");
  fireEvent.click(await button("Trennen: „Media“"));
  const detach = await button("Trennen");
  expect(text(detach.closest("dialog") as HTMLElement)).toContain(
    "auch wenn Sie den Ordner wieder verbinden.",
  );
  fireEvent.click(detach);
  await said("„Media“ wurde nicht getrennt. Der Server meldet: „No answer“");

  fireEvent.click(await button("Verbinden: „Films“"));
  const dialog = (await button("Verbinden")).closest("dialog") as HTMLElement;
  await choose("Family");
  await waitFor(() => {
    expect(text(dialog)).toContain(
      "Alle, die „Family“ öffnen können, sehen diese Dateien.",
    );
  });
  expect(await axeViolations(dialog)).toEqual([]);
  fireEvent.submit(inside(dialog, "form"));
  await waitFor(() => {
    expect(text(dialog)).toContain("In „Family“ gibt es diesen Namen schon.");
  });
});

it("says_in_german_what_to_do_about_a_folder", async () => {
  const { el } = open(
    () => [
      mountItem({ folder: MEDIA.id, state: "unavailable", problem: "empty" }),
    ],
    { german: true },
  );
  expect(text(await card(el))).toContain(
    "Der Ordner ist jetzt leer, enthielt aber 1.204 Objekte. Wahrscheinlich ist seine Festplatte nicht angeschlossen. Schließen Sie sie an und prüfen Sie dann noch einmal.",
  );
  await button("Noch einmal prüfen: „Media“");
  fireEvent.click(await button("Leeren Ordner verwenden: „Media“"));
  const dialog = (await button("Leeren Ordner verwenden")).closest(
    "dialog",
  ) as HTMLElement;
  expect(text(dialog)).toContain("Was „Dateien“ noch aus „Media“ anzeigt");
});
