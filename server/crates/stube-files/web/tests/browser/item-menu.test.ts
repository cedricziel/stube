import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, onTestFinished } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import {
  finger,
  middle,
  pressAndHold,
  session,
} from "../../../../../../web/packages/ui/test/browser/touch.ts";
import { pathId } from "../../src/api.ts";
import { mount } from "../../test/mount.ts";
// The app loads this when a place is first shown, which on a busy machine can outlast the
// wait for its rows.
import "../../src/PlaceList.svelte";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  objectDto,
  page as listingPage,
  problem,
  shareItem,
} from "../../test/fixtures.ts";

const ROOT = node(HOME, "");
const TRIPS = node(folderId(3), "Trips");
const LETTER = node(fileId(4), "letter.txt", { media_type: "text/plain" });
const PLAN = node(fileId(5), "plan.md", { media_type: "text/markdown" });
const SONG = node(fileId(6), "song.flac", { media_type: "audio/flac" });
const ALL = [TRIPS, LETTER, PLAN, SONG];
const MUSIC = {
  id: "music",
  version: "0.1.0",
  authorized: true,
  bundle: {},
  surface: {
    nav: { name: "Music", icon: "music" },
    routes: ["/music/track/{id}"],
    open_with: [{ mime: "audio/*", route: "/music/track/{id}" }],
    share_targets: [],
  },
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

async function open({
  route = `/folder/${HOME}`,
  items = ALL,
  mayEdit = true,
  api = {},
}: {
  route?: string;
  items?: typeof ALL;
  mayEdit?: boolean;
  api?: Record<string, unknown>;
} = {}) {
  await page.viewport(1280, 700);
  const el = document.createElement("div");
  el.style.height = "100vh";
  document.body.append(el);
  document.body.style.margin = "0";
  const base = filesContext({
    route,
    api: {
      ...SPACES,
      ...folder(ROOT, items),
      "POST /api/v1/authz/check": { allowed: mayEdit },
      "GET /api/v1/household/modules": {
        items: [{ ...MUSIC, enabled: true, protocols: [] }],
      },
      "GET /api/v1/ui/manifest": { modules: [MUSIC] },
      ...Object.fromEntries(
        ALL.map(({ id }) => [
          `DELETE /api/files/v1/nodes/${pathId(id)}`,
          () => new Response(null, { status: 204 }),
        ]),
      ),
      ...api,
    },
  });
  const ctx = {
    ...base,
    objects: {
      ...base.objects,
      resolve: (ids: readonly string[]) =>
        Promise.resolve(
          ids
            .filter((id) => id === TRIPS.id)
            .map((id) => ({ id, type: "files/folder", title: "Trips" })),
        ),
    },
  };
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  await waitFor(() => {
    expect(rows().length).toBeGreaterThan(0);
  });
  return { ctx: base };
}

const rows = () => [...document.querySelectorAll<HTMLElement>("[role=option]")];
function row(name: string): HTMLElement {
  const found = rows().find((each) => each.textContent.includes(name));
  if (!found) throw new Error(`no ${name}`);
  return found;
}
const list = () => document.querySelector("[role=listbox]");
const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const entries = () => [
  ...(menu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
];
const offered = () =>
  entries().map((each) => each.textContent.replace(/\s+/g, " ").trim());
const rightClick = (name: string) =>
  userEvent.click(row(name), { button: "right" });
async function choose(name: string): Promise<void> {
  const found = entries().find((each) =>
    each.textContent.trim().startsWith(name),
  );
  if (!found) throw new Error(`${name} is not offered`);
  await userEvent.click(found);
}
async function select(first: string, second: string): Promise<void> {
  await userEvent.click(row(first));
  await userEvent.keyboard("{Control>}");
  await userEvent.click(row(second));
  await userEvent.keyboard("{/Control}");
}
const picked = () =>
  ALL.map(({ name }) => name).filter((name) =>
    rows().some(
      (each) =>
        each.textContent.includes(name) &&
        each.getAttribute("aria-selected") === "true",
    ),
  );
const trashed = (calls: readonly string[]) =>
  calls.filter((call) => call.startsWith("DELETE"));

describe("The menu of an item in a folder", () => {
  it("offers_what_the_person_may_do_with_a_folder_a_file_and_a_note", async () => {
    await open();

    await rightClick("Trips");
    expect(menu()?.getAttribute("aria-label")).toBe("Actions for Trips");
    expect(offered()).toEqual([
      "Open Enter",
      "Details",
      "Move to…",
      "Rename F2",
      "Move to trash Delete",
    ]);
    await userEvent.keyboard("{Escape}");
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(list());

    await rightClick("plan.md");
    expect(offered().slice(0, 3)).toEqual([
      "Open Enter",
      "Edit note",
      "Details",
    ]);
    await userEvent.keyboard("{Escape}");

    await rightClick("song.flac");
    expect(offered().slice(0, 3)).toEqual([
      "Open Enter",
      "Open with Music",
      "Details",
    ]);
  });

  it("acts_on_the_item_under_the_pointer_and_keeps_the_selection", async () => {
    const { ctx } = await open();
    await userEvent.click(row("Trips"));

    await rightClick("letter.txt");
    await choose("Move to trash");

    await waitFor(() => {
      expect(rows()).toHaveLength(3);
    });
    expect(trashed(ctx.calls.api)).toEqual([
      `DELETE /api/files/v1/nodes/${pathId(LETTER.id)}`,
    ]);
    expect(picked()).toEqual(["Trips"]);
  });

  it("acts_on_every_selected_item", async () => {
    const { ctx } = await open();
    await select("Trips", "letter.txt");

    await rightClick("letter.txt");
    expect(menu()?.getAttribute("aria-label")).toBe("Actions for 2 items");
    expect(offered()).toEqual(["Move to…", "Move to trash Delete"]);
    await choose("Move to trash");

    await waitFor(() => {
      expect(trashed(ctx.calls.api)).toHaveLength(2);
    });
  });

  it("shows_the_details_of_an_item_beside_the_selection", async () => {
    await open();
    const heading = () => document.querySelector("aside h2")?.textContent;
    await userEvent.click(row("Trips"));

    await rightClick("letter.txt");
    await choose("Details");

    await waitFor(() => {
      expect(heading()).toBe("letter.txt");
    });
    expect(picked()).toEqual(["Trips"]);
    await userEvent.click(row("song.flac"));
    expect(heading()).toBe("song.flac");
  });

  it("renames_the_item_asked_about", async () => {
    await open();
    await userEvent.click(row("Trips"));

    await rightClick("letter.txt");
    await choose("Rename");

    await waitFor(() => {
      expect(
        document.querySelector<HTMLInputElement>("dialog[open] input")?.value,
      ).toBe("letter.txt");
    });
  });

  it("opens_by_key_on_the_active_item", async () => {
    await open();
    await userEvent.click(row("Trips"));
    await userEvent.keyboard("{ArrowDown}{Shift>}{F10}{/Shift}");

    expect(menu()?.getAttribute("aria-label")).toBe("Actions for letter.txt");
  });

  it("changes_nothing_for_a_person_who_may_only_look", async () => {
    await open({ mayEdit: false });
    await waitFor(() => {
      expect(document.querySelector(".bar")?.textContent).not.toContain(
        "New folder",
      );
    });

    await rightClick("plan.md");
    expect(offered()).toEqual(["Open Enter", "Details"]);
  });

  it("changes_nothing_on_an_external_disk", async () => {
    await open({ items: ALL.map((item) => ({ ...item, origin: "external" })) });

    await rightClick("letter.txt");
    expect(offered()).toEqual(["Open Enter", "Details"]);
    await userEvent.keyboard("{Escape}");
    await select("Trips", "letter.txt");
    await rightClick("Trips");
    expect(menu()).toBeNull();
  });

  it("selects_by_press_and_hold_and_offers_the_same_actions_in_the_sheet", async () => {
    await open();

    await pressAndHold(row("letter.txt"));

    const sheet = await waitFor(() => {
      const found = document.querySelector("dialog[open]");
      if (!found) throw new Error("no sheet");
      return found;
    });
    expect(menu()).toBeNull();
    expect(picked()).toEqual(["letter.txt"]);
    expect(
      [...sheet.querySelectorAll(".sheet button")].map((each) =>
        each.textContent.trim(),
      ),
    ).toEqual(["Open", "Details", "Move to…", "Rename", "Move to trash"]);
  });
});

describe("The menu of an item in a place", () => {
  it("opens_a_shared_folder", async () => {
    // The list still updates once while the folder already loads.
    const broken: string[] = [];
    const note = (event: ErrorEvent): void => void broken.push(event.message);
    window.addEventListener("error", note);
    onTestFinished(() => {
      window.removeEventListener("error", note);
    });
    const { ctx } = await open({
      route: "/shared",
      api: {
        "GET /api/v1/shares?subject=me&limit=200": listingPage([
          shareItem({
            id: "stube:core:share:0190aa00-0000-7000-8000-000000000041",
            object: objectDto(TRIPS.id, "files/folder", "Trips"),
            subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
            role: "viewer",
            created_by: null,
          }),
        ]),
        "POST /api/v1/objects/resolve": {
          items: [objectDto(TRIPS.id, "files/folder", "Trips")],
          not_found: [],
        },
      },
    });

    await rightClick("Trips");
    expect(offered()).toEqual(["Open Enter"]);
    await choose("Open");

    expect(ctx.calls.navigate).toEqual([
      { path: `/folder/${TRIPS.id}`, replace: false },
    ]);
    await new Promise((done) => setTimeout(done, 100));
    expect(broken).toEqual([]);
  });

  const trashItem = (item: typeof LETTER) => ({
    ...item,
    parent: folderId(3),
    original_path: "Projects/",
    trashed_at: item.modified_at,
    trashed_by: null,
    purge_at: "2027-01-01T10:00:00Z",
  });
  const trashRoute = "GET /api/files/v1/spaces/sp_home/trash?limit=200";
  const restorePath = (item: typeof LETTER) =>
    `/api/files/v1/trash/${pathId(item.id)}/restore`;
  const restoreKey = (item: typeof LETTER) => `POST ${restorePath(item)}`;

  it("restores_a_trashed_item_from_its_menu", async () => {
    const asked: Request[] = [];
    const { ctx } = await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER)]),
        "POST /api/v1/authz/check": { allowed: true },
        [restoreKey(LETTER)]: (request: Request) => {
          asked.push(request);
          return Response.json({
            ...LETTER,
            name: "letter (1).txt",
            parent: folderId(3),
          });
        },
      },
    });
    let kept = false;
    const see = (event: Event) => {
      kept = !event.defaultPrevented;
      event.preventDefault();
    };
    window.addEventListener("contextmenu", see);
    await rightClick("letter.txt");
    window.removeEventListener("contextmenu", see);
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Restore"]);
    });

    expect(kept, "the app's menu replaces the system menu").toBe(false);
    expect(menu()?.getAttribute("aria-label")).toBe("Actions for letter.txt");
    await choose("Restore");
    await waitFor(() => {
      expect(rows()).toHaveLength(0);
    });
    expect(asked).toHaveLength(1);
    expect(await asked[0]?.json()).toEqual({});
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "letter.txt restored as letter (1).txt in its previous folder.",
    );
  });

  it("restores_the_selected_trash_items_from_the_keyboard_menu", async () => {
    const restored: string[] = [];
    const answer = (item: typeof LETTER) => (request: Request) => {
      restored.push(new URL(request.url).pathname);
      return Response.json({ ...item, parent: folderId(3) });
    };
    const { ctx } = await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": { allowed: true },
        [restoreKey(LETTER)]: answer(LETTER),
        [restoreKey(PLAN)]: answer(PLAN),
      },
    });
    await select("letter.txt", "plan.md");
    (list() as HTMLElement).focus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Restore"]);
    });

    expect(menu()?.getAttribute("aria-label")).toBe("Actions for 2 items");
    await choose("Restore");
    await waitFor(() => {
      expect(rows()).toHaveLength(0);
    });
    await waitFor(() => {
      const place = document.querySelector(".place");
      expect(place).not.toBeNull();
      expect(document.activeElement).toBe(place);
    });
    expect(restored.sort()).toEqual(
      [restorePath(LETTER), restorePath(PLAN)].sort(),
    );
    expect(ctx.calls.toast.at(-1)?.message).toBe("2 items restored.");
  });

  it("long_press_on_a_selected_trash_item_keeps_the_selection_and_restores_it", async () => {
    const restored: string[] = [];
    const answer = (item: typeof LETTER) => (request: Request) => {
      restored.push(new URL(request.url).pathname);
      return Response.json({ ...item, parent: folderId(3) });
    };
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": { allowed: true },
        [restoreKey(LETTER)]: answer(LETTER),
        [restoreKey(PLAN)]: answer(PLAN),
      },
    });
    await select("letter.txt", "plan.md");
    await waitFor(() => {
      expect(
        [...document.querySelectorAll("button")].some(
          (button) => button.textContent.trim() === "Restore",
        ),
      ).toBe(true);
    });

    await pressAndHold(row("letter.txt"));
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Restore"]);
    });
    expect(menu()?.getAttribute("aria-label")).toBe("Actions for 2 items");
    expect(picked()).toEqual(["letter.txt", "plan.md"]);
    await choose("Restore");
    await waitFor(() => {
      expect(rows()).toHaveLength(0);
    });
    expect(restored.sort()).toEqual(
      [restorePath(LETTER), restorePath(PLAN)].sort(),
    );
  });

  it("opens_an_unselected_menu_target_immediately_and_waits_for_a_slow_answer", async () => {
    const asked: string[] = [];
    let answer: ((response: Response) => void) | undefined;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": async (request: Request) => {
          const body = (await request.json()) as { object: string };
          asked.push(body.object);
          if (body.object === LETTER.id)
            return new Promise<Response>((resolve) => {
              answer = resolve;
            });
          return Response.json({ allowed: true });
        },
        [restoreKey(LETTER)]: () =>
          Response.json({ ...LETTER, parent: folderId(3) }),
        [restoreKey(PLAN)]: () =>
          Response.json({ ...PLAN, parent: folderId(3) }),
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(asked).toEqual([]);

    await rightClick("letter.txt");
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Checking…"]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        true,
      );
      expect(asked).toEqual([LETTER.id]);
      expect(answer).toBeDefined();
    });
    expect(picked()).toEqual([]);
    answer?.(Response.json({ allowed: true }));
    await waitFor(() => {
      expect(offered()).toEqual(["Restore"]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        false,
      );
    });
    expect(menu()?.getAttribute("aria-label")).toBe("Actions for letter.txt");
    expect(picked()).toEqual([]);
    await userEvent.keyboard("{Escape}");
  });

  it("shows_a_disabled_singular_denial_after_a_slow_no", async () => {
    let answer: ((response: Response) => void) | undefined;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER)]),
        "POST /api/v1/authz/check": () =>
          new Promise<Response>((resolve) => {
            answer = resolve;
          }),
      },
    });
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(offered()).toEqual(["Checking…"]);
      expect(answer).toBeDefined();
    });
    answer?.(Response.json({ allowed: false }));
    await waitFor(() => {
      expect(offered()).toEqual(["You can’t restore this item."]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        true,
      );
    });
    await userEvent.keyboard("{Escape}");
  });

  it("shows_a_disabled_plural_denial_after_a_slow_no", async () => {
    const answers: ((response: Response) => void)[] = [];
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": () =>
          new Promise<Response>((resolve) => {
            answers.push(resolve);
          }),
      },
    });
    await select("letter.txt", "plan.md");
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(answers).toHaveLength(2);
      expect(offered()).toEqual(["Checking…"]);
    });
    for (const answer of answers) answer(Response.json({ allowed: false }));
    await waitFor(() => {
      expect(offered()).toEqual(["You can’t restore these items."]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        true,
      );
    });
    expect(picked()).toEqual(["letter.txt", "plan.md"]);
    await userEvent.keyboard("{Escape}");
  });

  it("shows_a_disabled_mixed_denial_after_a_slow_no_like_the_toolbar", async () => {
    let answer: ((response: Response) => void) | undefined;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": async (request: Request) => {
          const body = (await request.json()) as { object: string };
          if (body.object === LETTER.id)
            return new Promise<Response>((resolve) => {
              answer = resolve;
            });
          return Response.json({ allowed: true });
        },
      },
    });
    await select("letter.txt", "plan.md");
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(offered()).toEqual(["Checking…"]);
      expect(answer).toBeDefined();
    });
    answer?.(Response.json({ allowed: false }));
    await waitFor(() => {
      expect(offered()).toEqual(["Some selected items can’t be restored."]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        true,
      );
      expect(
        [...document.querySelectorAll("[role=toolbar]")].some((toolbar) =>
          toolbar.textContent.includes(
            "Some selected items can’t be restored.",
          ),
        ),
      ).toBe(true);
    });
    expect(picked()).toEqual(["letter.txt", "plan.md"]);
    await userEvent.keyboard("{Escape}");
  });

  it("offers_try_again_in_the_menu_after_a_failed_check", async () => {
    let tries = 0;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER)]),
        "POST /api/v1/authz/check": () => {
          tries += 1;
          return tries === 1
            ? problem(503, "urn:stube:problem:unavailable", "Not now")
            : Response.json({ allowed: true });
        },
      },
    });
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(offered()).toEqual(["Try again"]);
      expect((entries()[0] as HTMLButtonElement | undefined)?.disabled).toBe(
        false,
      );
    });
    const retry = entries()[0];
    if (!retry) throw new Error("no Try again");
    await userEvent.click(retry);
    await waitFor(() => {
      expect(tries).toBe(2);
    });
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(offered()).toEqual(["Restore"]);
    });
    await userEvent.keyboard("{Escape}");
  });

  it("offers_try_again_from_the_menu_while_a_sibling_lookup_is_pending", async () => {
    let letterTries = 0;
    let planTries = 0;
    let finishPlan: ((response: Response) => void) | undefined;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": async (request: Request) => {
          const body = (await request.json()) as { object: string };
          if (body.object === LETTER.id) {
            letterTries += 1;
            return letterTries === 1
              ? problem(503, "urn:stube:problem:unavailable", "Not now")
              : Response.json({ allowed: true });
          }
          planTries += 1;
          return new Promise<Response>((resolve) => {
            finishPlan = resolve;
          });
        },
        [restoreKey(LETTER)]: () =>
          Response.json({ ...LETTER, parent: folderId(3) }),
        [restoreKey(PLAN)]: () =>
          Response.json({ ...PLAN, parent: folderId(3) }),
      },
    });
    await select("letter.txt", "plan.md");
    await waitFor(() => {
      expect(letterTries).toBe(1);
      expect(planTries).toBe(1);
      expect(finishPlan).toBeDefined();
    });
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Try again"]);
    });
    expect(letterTries).toBe(1);
    expect(planTries).toBe(1);
    await choose("Try again");
    await waitFor(() => {
      expect(letterTries).toBe(2);
    });
    expect(planTries).toBe(1);
    finishPlan?.(Response.json({ allowed: true }));
    await waitFor(() => {
      expect(
        [...document.querySelectorAll("button")].some(
          (button) => button.textContent.trim() === "Restore",
        ),
      ).toBe(true);
    });
    await rightClick("letter.txt");
    await waitFor(() => {
      expect(offered()).toEqual(["Restore"]);
      expect(menu()?.getAttribute("aria-label")).toBe("Actions for 2 items");
    });
    expect(letterTries).toBe(2);
    expect(planTries).toBe(1);
  });

  it("closes_the_menu_on_escape_before_a_slow_reply_and_keeps_keyboard_focus", async () => {
    let answer: ((response: Response) => void) | undefined;
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER)]),
        "POST /api/v1/authz/check": () =>
          new Promise<Response>((resolve) => {
            answer = resolve;
          }),
      },
    });
    await userEvent.click(row("letter.txt"));
    (list() as HTMLElement).focus();
    await userEvent.keyboard("{Shift>}{F10}{/Shift}");
    await waitFor(() => {
      expect(menu()).not.toBeNull();
      expect(offered()).toEqual(["Checking…"]);
      expect(answer).toBeDefined();
    });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(menu()).toBeNull();
    });
    expect(document.activeElement).toBe(list());
    answer?.(Response.json({ allowed: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(list());
    expect(picked()).toEqual(["letter.txt"]);
  });

  it("does_no_permission_checks_on_hover_or_touch_scroll", async () => {
    const asked: string[] = [];
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER), trashItem(PLAN)]),
        "POST /api/v1/authz/check": async (request: Request) => {
          const body = (await request.json()) as { object: string };
          asked.push(body.object);
          return Response.json({ allowed: true });
        },
      },
    });
    await waitFor(() => row("letter.txt"));
    await userEvent.hover(row("letter.txt"));
    await userEvent.hover(row("plan.md"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(asked).toEqual([]);

    await session().send("Emulation.setTouchEmulationEnabled", {
      enabled: true,
      maxTouchPoints: 1,
    });
    try {
      const at = middle(row("letter.txt"));
      await finger("touchStart", [at]);
      await finger("touchMove", [{ x: at.x, y: at.y + 40 }]);
      await new Promise((resolve) => setTimeout(resolve, 700));
      await finger("touchEnd", []);
    } finally {
      await session().send("Emulation.setTouchEmulationEnabled", {
        enabled: false,
      });
    }
    expect(asked).toEqual([]);
    expect(menu()).toBeNull();
  });

  it("leaves_the_trash_without_restore_when_delete_is_not_allowed", async () => {
    await open({
      route: "/trash/sp_home",
      api: {
        [trashRoute]: listingPage([trashItem(LETTER)]),
        "POST /api/v1/authz/check": { allowed: false },
      },
    });
    await userEvent.click(row("letter.txt"));
    await waitFor(() => {
      expect(
        [...document.querySelectorAll("[role=toolbar]")].some((toolbar) =>
          toolbar.textContent.includes("You can’t restore this item."),
        ),
      ).toBe(true);
    });
    expect(
      [...document.querySelectorAll("button")].some(
        (button) => button.textContent.trim() === "Restore",
      ),
    ).toBe(false);
    let kept = true;
    const see = (event: Event) => {
      kept = !event.defaultPrevented;
      event.preventDefault();
    };
    window.addEventListener("contextmenu", see);
    await rightClick("letter.txt");
    window.removeEventListener("contextmenu", see);
    expect(kept).toBe(true);
    expect(menu()).toBeNull();
  });
});
