import type { ApiAccess } from "@stube/sdk";
import { fireEvent, waitFor as poll } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { uploads } from "../src/upload.ts";
import { axeViolations as violations } from "./axe.ts";
import {
  FAMILY,
  HOME,
  SPACES,
  SPACES_PATH,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  nodePath,
  pathPath,
  problem,
} from "./fixtures.ts";
import { jpeg, picture } from "./letter-pictures.ts";
import { type FakeServer, fakeServer } from "./upload-server.ts";

const TODAY = "2026-12-28";
const LETTER = fileId(9);
const PAPERWORK = node(folderId(7), "Paperwork");

/** Counts the tests that ended. */
let ended = 0;
/**
 * Vitest does not stop a test that ran out of time. What such a test still waits for fails, so that it
 * never goes on in the page of the next one.
 */
async function own<T>(wait: (still: () => void) => Promise<T>): Promise<T> {
  const before = ended;
  const still = (): void => {
    if (ended !== before) throw new Error("this test has ended");
  };
  const found = await wait(still);
  still();
  return found;
}
const waitFor = <T>(look: () => T): Promise<T> =>
  own((still) =>
    poll(() => {
      still();
      return look();
    }),
  );
const axeViolations = (el: Element): Promise<string[]> =>
  own(() => violations(el));

const cleanup: (() => unknown)[] = [];
// The first dialog and the first look of axe cost a multiple of the next ones. On a busy machine that
// took the first test past its time, so it is done before the tests, as `warm-parts.ts` does.
beforeAll(async () => {
  URL.createObjectURL = () => "blob:0";
  files();
  await openDialog();
  await addPages(1);
  await axeViolations(dialog());
  await clear();
}, 60_000);
beforeEach(() => {
  let made = 0;
  URL.createObjectURL = () => `blob:${String(++made)}`;
  URL.revokeObjectURL = () => undefined;
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(`${TODAY}T12:00:00Z`) });
});
afterEach(clear);
async function clear(): Promise<void> {
  ended += 1;
  for (const off of cleanup.splice(0)) await off();
  await uploads.idle();
  uploads.clear();
  vi.useRealTimers();
  localStorage.clear();
  document.body.replaceChildren();
}

/** Whether the caller may do `permission` on `object`. */
type May = (permission: string, object: string) => boolean;

function files(
  api: Record<string, unknown> = {},
  {
    may = () => true,
    server = fakeServer(),
  }: { may?: May; server?: FakeServer } = {},
) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), []),
      ...folder(node(FAMILY, ""), []),
      ...api,
    },
  });
  const access: ApiAccess = {
    ...base.api,
    fetch: async (path, init) => {
      if (path === "/api/v1/authz/check") {
        const asked = JSON.parse(init?.body as string) as {
          permission: string;
          object: string;
        };
        return Response.json({ allowed: may(asked.permission, asked.object) });
      }
      if (
        /^\/api\/v1\/(shares|share-links)\?/.test(path) &&
        !(`GET ${path}` in api)
      )
        return Response.json({ items: [], next_cursor: null });
      return path.startsWith("/api/v1/uploads") ||
        path.endsWith("/paperwork") ||
        (init?.method === "POST" && path.startsWith("/api/files/v1/f"))
        ? server.api.fetch(path, init)
        : base.api.fetch(path, init);
    },
  };
  const handle = mount(el, { ...base, api: access });
  cleanup.push(() => handle.unmount());
  return { server, ctx: base };
}

const named = (label: string): HTMLElement => {
  const found = [
    ...document.body.querySelectorAll<HTMLElement>("button, [role=menuitem]"),
  ].find(
    (candidate) =>
      (candidate.getAttribute("aria-label") ?? candidate.textContent).trim() ===
      label,
  );
  if (!found) throw new Error(`no ${label}`);
  return found;
};
const click = async (label: string): Promise<void> => {
  const target = await waitFor(() => {
    const found = named(label);
    expect((found as HTMLButtonElement).disabled).not.toBe(true);
    return found;
  });
  fireEvent.click(target);
};
/** Opens the space `name` in the folder picker. */
const enter = async (name: string): Promise<void> => {
  await click("Up");
  const space = await waitFor(() => {
    const found = [...dialog().querySelectorAll("[data-dest]")].find(
      (row) => row.textContent.trim() === name,
    );
    if (!found) throw new Error(`no ${name}`);
    return found;
  });
  fireEvent.click(space);
};
const dialog = (): HTMLElement => {
  const found = [...document.body.querySelectorAll<HTMLElement>("dialog")].find(
    (candidate) => candidate.textContent.includes("Add paperwork"),
  );
  if (!found) throw new Error("no dialog");
  return found;
};
const says = (text: string): Promise<void> =>
  waitFor(() => {
    expect(dialog().textContent.replace(/\s+/g, " ")).toContain(text);
  });
const pagesShown = (): (string | null)[] =>
  [...dialog().querySelectorAll("li img")].map((img) =>
    img.getAttribute("src"),
  );

async function openDialog(): Promise<void> {
  await click("Upload");
  await click("Add paperwork");
  await waitFor(dialog);
}
function choose(...chosen: File[]): void {
  const input = dialog().querySelector<HTMLInputElement>("input[type=file]");
  if (!input) throw new Error("no input");
  Object.defineProperty(input, "files", { configurable: true, value: chosen });
  fireEvent.change(input);
}
async function addPages(count: number): Promise<void> {
  choose(
    ...Array.from({ length: count }, (_, i) =>
      picture(`IMG_${String(i)}.jpg`, jpeg()),
    ),
  );
  await waitFor(() => {
    expect(pagesShown()).toHaveLength(count);
  });
}
const uploaded = (server: FakeServer): string =>
  [...server.uploads.values()]
    .flatMap((upload) => upload.bytes)
    .map((bytes) =>
      Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""),
    )
    .join("");

it("the_first_letter_makes_the_folder_in_home", async () => {
  const { server, ctx } = files();
  await openDialog();
  await says("Home / Paperwork");
  await says("Only you can see what's in here");
  expect(server.folders).toEqual([]);
  await addPages(2);
  expect(await axeViolations(dialog())).toEqual([]);
  await click("Add letter");

  await waitFor(() => {
    expect(server.files).toHaveLength(1);
  });
  const made = server.folders[0];
  expect(made).toMatchObject({ parent: HOME, name: "Paperwork" });
  expect(server.files[0]).toMatchObject({
    parent: made?.id,
    name: `Letter ${TODAY}.pdf`,
    media_type: "application/pdf",
  });
  expect(uploaded(server)).toContain("/Count 2");
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: `Letter ${TODAY}.pdf is in Home / Paperwork.`,
      opts: { kind: "success" },
    });
  });
});

it("a_lost_connection_is_not_told_as_an_answer_of_the_server", async () => {
  const server = fakeServer();
  const send = server.api.fetch.bind(server.api);
  server.api.fetch = (path, init) =>
    path === "/api/files/v1/folders"
      ? Promise.reject(new TypeError("Failed to fetch"))
      : send(path, init);
  files({}, { server });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await says(
    "The folder Paperwork could not be made. The connection was lost.",
  );
});

it("a_folder_that_finds_no_room_says_which_storage_is_full", async () => {
  const server = fakeServer();
  const send = server.api.fetch.bind(server.api);
  server.api.fetch = (path, init) =>
    path === "/api/files/v1/folders"
      ? Promise.resolve(
          problem(
            507,
            "urn:stube:problem:insufficient-storage",
            "Insufficient storage",
            { scope: "household" },
          ),
        )
      : send(path, init);
  files({}, { server });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await says(
    "The folder Paperwork could not be made. This household's storage is full. Ask a household admin for more space.",
  );
});

it("pages_can_be_moved_and_removed", async () => {
  files();
  await openDialog();
  await addPages(3);
  const [first, second, third] = pagesShown();
  expect(named("Move page 1 up")).toHaveProperty("disabled", true);

  await click("Move page 3 up");
  await waitFor(() => {
    expect(pagesShown()).toEqual([first, third, second]);
    expect(document.activeElement).toBe(named("Move page 2 up"));
  });
  await says("Page 3 is now page 2.");
  await click("Remove page 1");
  await waitFor(() => {
    expect(pagesShown()).toEqual([third, second]);
    expect(document.activeElement).toBe(named("Remove page 1"));
  });
  await click("Remove page 2");
  await click("Remove page 1");
  await waitFor(() => {
    expect(document.activeElement).toBe(named("Choose photos or a PDF"));
  });
  expect(named("Add letter")).toHaveProperty("disabled", true);
});

it("a_folder_without_edit_cannot_be_chosen", async () => {
  const { server } = files(
    {},
    { may: (permission, object) => permission !== "edit" || object !== FAMILY },
  );
  await openDialog();
  await addPages(1);
  await click("Choose another folder");
  await enter("Family");
  await says("You don't have permission to add files to Family.");
  expect(named("Add letter")).toHaveProperty("disabled", true);
  expect(server.files).toEqual([]);
});

it("a_folder_that_was_closed_meanwhile_keeps_the_pages", async () => {
  const { server } = files({}, { may: (permission) => permission !== "edit" });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await says("You no longer have permission to add files to Home.");
  expect(pagesShown()).toHaveLength(1);
  expect(server.log).toEqual([]);
});

it("a_shared_folder_says_who_sees_it", async () => {
  const { server } = files({
    [SPACES_PATH]: {
      items: [
        { id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" },
        {
          id: "sp_family",
          kind: "shared",
          name: "Family",
          root: FAMILY,
          state: "s1",
          audience: "members",
        },
      ],
    },
    [nodePath(FAMILY)]: node(FAMILY, ""),
    [pathPath(FAMILY)]: { items: [] },
  });
  await openDialog();
  await click("Choose another folder");
  await enter("Family");
  await says("Household members can see what's in here");
  await addPages(1);
  await click("Add letter");
  await waitFor(() => {
    expect(server.files[0]?.parent).toBe(FAMILY);
  });

  // The next letter starts there again, and says it again.
  await openDialog();
  await says("Household members can see what's in here");
  expect(server.folders).toEqual([]);
});

it("a_folder_made_meanwhile_is_shown_before_the_letter_goes_there", async () => {
  const server = fakeServer();
  server.folders.push({ parent: HOME, name: "Paperwork", id: PAPERWORK.id });
  files({ [nodePath(PAPERWORK.id)]: PAPERWORK }, { server });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await says("There is a folder Paperwork already. Check who can see it");
  expect(server.files).toEqual([]);
  await click("Add letter");
  await waitFor(() => {
    expect(server.files[0]?.parent).toBe(PAPERWORK.id);
  });
});

it("a_last_folder_that_is_gone_gives_way_to_paperwork", async () => {
  localStorage.setItem(
    `stube.files.paperwork.${JSON.stringify([filesContext().session.accountId, filesContext().session.householdId])}`,
    folderId(55),
  );
  files({
    [nodePath(folderId(55))]: () => problem(404, "urn:stube:problem:not-found"),
    [pathPath(folderId(55))]: () => problem(404, "urn:stube:problem:not-found"),
    ...folder(node(HOME, ""), [PAPERWORK]),
  });
  await openDialog();
  await says("Home / Paperwork");
});

it("it_says_that_the_photos_stay_and_place_data_goes", async () => {
  files();
  await openDialog();
  await says(
    "The photos become one PDF without place and camera data. The photos themselves are not changed or deleted.",
  );
});

it("a_picture_that_cannot_be_read_is_named", async () => {
  files();
  await openDialog();
  choose(
    picture("page 1.heic", new Uint8Array([1])),
    picture("page 2.jpg", jpeg()),
  );
  await says(
    "page 1.heic is not a picture this device can show, so it was left out.",
  );
  expect(pagesShown()).toHaveLength(1);
});

it("a_pdf_goes_as_it_is", async () => {
  const { server } = files();
  await openDialog();
  choose(
    new File(["%PDF-1.7 my scan"], "Scan 12.pdf", { type: "application/pdf" }),
  );
  await says("Scan 12.pdf");
  await click("Add letter");
  await waitFor(() => {
    expect(server.files[0]?.name).toBe("Scan 12.pdf");
  });
  expect(uploaded(server)).toBe("%PDF-1.7 my scan");
});

it("a_retry_after_a_lost_answer_makes_one_file", async () => {
  const server = fakeServer();
  const { ctx } = files({}, { server });
  const keys: (string | null)[] = [];
  const { api } = server;
  const send: ApiAccess["fetch"] = (path, init) => api.fetch(path, init);
  const lost: ApiAccess["fetch"] = async (path, init) => {
    if (path.endsWith("/paperwork"))
      return Response.json({ paperwork: null, etag: '"2"', can_edit: true });
    if (path !== "/api/files/v1/files") return send(path, init);
    const key = new Headers(init?.headers).get("idempotency-key");
    keys.push(key);
    if (keys.length > 1)
      return Response.json(
        { id: "x", name: `Letter ${TODAY}.pdf` },
        { status: 201 },
      );
    await send(path, init);
    throw new TypeError("connection lost");
  };
  Object.assign(server, { api: { ...api, fetch: lost } });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await click(`Retry Letter ${TODAY}.pdf`);
  await waitFor(() => {
    expect(ctx.calls.toast).toHaveLength(1);
  });
  expect(keys).toHaveLength(2);
  expect(keys[0]).toBeTruthy();
  expect(keys[1]).toBe(keys[0]);
  expect(server.files).toHaveLength(1);
});

/** Answers the paperwork route of the uploaded letter with `status`. */
function noting(
  server: FakeServer,
  status = 200,
): { etag: string | null; body: unknown }[] {
  const noted: { etag: string | null; body: unknown }[] = [];
  const fetch = server.api.fetch.bind(server.api);
  server.api.fetch = async (path, init) => {
    if (path === "/api/files/v1/files" && init?.method === "POST") {
      const made = await fetch(path, init);
      const body = (await made.json()) as object;
      return Response.json(
        { ...body, id: LETTER, version: 7 },
        { status: made.status },
      );
    }
    if (!path.endsWith("/paperwork")) return fetch(path, init);
    noted.push({
      etag: new Headers(init?.headers).get("if-match"),
      body: JSON.parse(init?.body as string),
    });
    return status === 200
      ? Response.json({ paperwork: null, etag: '"8"', can_edit: true })
      : problem(status, "urn:stube:problem:forbidden");
  };
  return noted;
}
const fill = (label: string, value: string): void => {
  const field = [...dialog().querySelectorAll("label")].find(
    (l) => l.textContent.trim() === label,
  );
  const input = dialog().querySelector(`#${CSS.escape(field?.htmlFor ?? "")}`);
  if (!input) throw new Error(`no ${label}`);
  fireEvent.input(input, { target: { value } });
  fireEvent.blur(input);
};

it("a_letter_is_added_with_its_sender_date_and_amount", async () => {
  const server = fakeServer();
  const noted = noting(server);
  files({}, { server });
  await openDialog();
  await addPages(1);
  fill("Sender", "Stadtwerke");
  fill("Date on it", "2026-11-03");
  fill("Amount", "abc");
  await says("Enter an amount such as €84.20.");
  expect((named("Add letter") as HTMLButtonElement).disabled).toBe(true);
  expect(await axeViolations(dialog())).toEqual([]);
  fill("Amount", "84,20");
  await click("Add letter");
  await waitFor(() => {
    expect(noted).toEqual([
      {
        etag: '"7"',
        body: {
          supplier: "Stadtwerke",
          document_date: "2026-11-03",
          amount_minor: 8420,
          currency: "EUR",
        },
      },
    ]);
  });
});

it("a_letter_without_values_is_paperwork_too", async () => {
  const server = fakeServer();
  const noted = noting(server);
  files({}, { server });
  await openDialog();
  await addPages(1);
  await click("Add letter");
  await waitFor(() => {
    expect(noted.map(({ body }) => body)).toEqual([
      {
        supplier: null,
        document_date: null,
        amount_minor: null,
        currency: null,
      },
    ]);
  });
});

const saved = `Letter ${TODAY}.pdf is saved, but`;
const typed = {
  supplier: "Stadtwerke",
  document_date: null,
  amount_minor: null,
  currency: null,
};

/** The server refuses the values of a letter once; `now` is what it holds after that. */
async function refusedOnce(sender: string, now: () => Response) {
  const server = fakeServer();
  const noted = noting(server, 503);
  const { ctx } = files({}, { server });
  await openDialog();
  await addPages(1);
  if (sender) fill("Sender", sender);
  await click("Add letter");
  const asked = () => ctx.calls.toast.filter(({ opts }) => opts?.action);
  await waitFor(() => {
    expect(asked()).toHaveLength(1);
  });
  const fetch = server.api.fetch.bind(server.api);
  server.api.fetch = async (path, init) => {
    if (!path.endsWith("/paperwork")) return fetch(path, init);
    if ((init?.method ?? "GET") === "GET") return now();
    noted.push({
      etag: new Headers(init?.headers).get("if-match"),
      body: JSON.parse(init?.body as string),
    });
    return Response.json({ paperwork: null, etag: '"10"', can_edit: true });
  };
  noted.length = 0;
  const [first] = asked();
  expect(first?.opts?.action?.label).toBe("Try again");
  return {
    ctx,
    noted,
    message: first?.message,
    again: () => first?.opts?.action?.run(),
  };
}
const holding = (paperwork: unknown) => () =>
  Response.json({ paperwork, etag: '"9"', can_edit: true });

it("a_letter_that_was_not_marked_says_so_and_can_be_tried_again", async () => {
  const { ctx, noted, message, again } = await refusedOnce("", holding(null));
  expect(message).toBe(
    `${saved} not marked as paperwork yet. Add a sender, date or amount in Details.`,
  );
  again();
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: `Letter ${TODAY}.pdf is marked as paperwork.`,
      opts: { kind: "success" },
    });
  });
  // With the version that the letter has now: it may have been renamed meanwhile.
  expect(noted).toEqual([{ etag: '"9"', body: { ...typed, supplier: null } }]);
});

it("the_values_can_be_tried_again", async () => {
  const { ctx, noted, again } = await refusedOnce("Stadtwerke", holding(null));
  again();
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: `Sender, date and amount of Letter ${TODAY}.pdf are saved.`,
      opts: { kind: "success" },
    });
  });
  expect(noted).toEqual([{ etag: '"9"', body: typed }]);
});

it("trying_again_overwrites_nobody", async () => {
  const { ctx, noted, again } = await refusedOnce(
    "Stadtwerke",
    holding({ ...typed, supplier: "Waterworks" }),
  );
  again();
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: `Letter ${TODAY}.pdf has other values already. They were kept.`,
      opts: { kind: "info" },
    });
  });
  expect(noted).toEqual([]);
});

it("trying again after a lost answer finds the values there", async () => {
  const { ctx, noted, again } = await refusedOnce("Stadtwerke", holding(typed));
  again();
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual(
      expect.objectContaining({ opts: { kind: "success" } }),
    );
  });
  expect(noted).toEqual([]);
});

it("a letter that is gone is not tried again", async () => {
  const { ctx, again } = await refusedOnce("Stadtwerke", () =>
    problem(404, "urn:stube:problem:not-found"),
  );
  again();
  await waitFor(() => {
    expect(ctx.calls.toast.at(-1)).toEqual({
      message: `Letter ${TODAY}.pdf is no longer available.`,
      opts: { kind: "error" },
    });
  });
});

it("a_letter_is_kept_when_its_values_are_not_saved", async () => {
  const server = fakeServer();
  noting(server, 403);
  const { ctx } = files({}, { server });
  await openDialog();
  await addPages(1);
  fill("Sender", "Stadtwerke");
  await click("Add letter");
  await waitFor(() => {
    expect(ctx.calls.toast).toContainEqual({
      message: `${saved} not its sender, date and amount. Add them in Details.`,
      opts: {
        kind: "error",
        action: { label: "Try again", run: expect.any(Function) as () => void },
      },
    });
  });
  expect(server.files).toHaveLength(1);
});
