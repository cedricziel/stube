import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { pressAndHold } from "../../../../../../web/packages/ui/test/browser/touch.ts";
import { pathId } from "../../src/api.ts";
import { mount } from "../../src/index.ts";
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

async function open(
  { route = `/folder/${HOME}`, items = ALL, mayEdit = true, api = {} }: {
    route?: string;
    items?: typeof ALL;
    mayEdit?: boolean;
    api?: Record<string, unknown>;
  } = {},
) {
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
const menu = () => document.querySelector<HTMLElement>("[role=menu]:popover-open");
const entries = () => [
  ...(menu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
];
const offered = () =>
  entries().map((each) => each.textContent.replace(/\s+/g, " ").trim());
const rightClick = (name: string) => userEvent.click(row(name), { button: "right" });
async function choose(name: string): Promise<void> {
  const found = entries().find((each) => each.textContent.trim().startsWith(name));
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
        each.textContent.includes(name) && each.getAttribute("aria-selected") === "true",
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
    expect(offered().slice(0, 3)).toEqual(["Open Enter", "Edit note", "Details"]);
    await userEvent.keyboard("{Escape}");

    await rightClick("song.flac");
    expect(offered().slice(0, 3)).toEqual(["Open Enter", "Open with Music", "Details"]);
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
      expect(document.querySelector(".bar")?.textContent).not.toContain("New folder");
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
      [...sheet.querySelectorAll(".sheet button")].map((each) => each.textContent.trim()),
    ).toEqual(["Open", "Details", "Move to…", "Rename", "Move to trash"]);
  });
});

describe("The menu of an item in a place", () => {
  it("opens_a_shared_folder", async () => {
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
      },
    });

    await rightClick("Trips");
    expect(offered()).toEqual(["Open Enter"]);
    await choose("Open");

    expect(ctx.calls.navigate).toEqual([
      { path: `/folder/${TRIPS.id}`, replace: false },
    ]);
  });

  it("leaves_the_menu_of_the_system_in_the_trash", async () => {
    await open({
      route: "/trash/sp_home",
      api: {
        "GET /api/files/v1/spaces/sp_home/trash?limit=200": listingPage([
          { ...LETTER, original_path: "letter.txt", trashed_at: LETTER.modified_at },
        ]),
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

    expect(menu()).toBeNull();
    expect(kept).toBe(true);
  });
});
