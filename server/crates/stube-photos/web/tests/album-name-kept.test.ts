import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH, albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  photo,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { chooseAction } from "./album-action-helpers.ts";

beforeAll(polyfillDialog);

type Answer = () => Response | Promise<Response>;
interface Refresh {
  readonly list?: Answer;
  readonly month?: Answer;
}

const etag = (value: string) => ({
  headers: { "content-type": "application/json", etag: value },
});
const listOf = (count: number, tag: string) =>
  json(
    { buckets: [{ key: "2026-07", count, etag: `"${tag}"` }] },
    etag(`"l-${tag}"`),
  );

/** The page at `path`; once `refresh()` ran, the timeline answers as `later` says. */
function start(path: string, later: Refresh) {
  let refreshed = false;
  const page = open(path, {
    albums: () => pageOf([album(1)]),
    detail: () => json(detailOf(1)),
    timeline: (url) => {
      if (url.pathname.endsWith("/buckets"))
        return refreshed
          ? (later.list ?? (() => listOf(3, "b")))()
          : listOf(2, "a");
      return refreshed
        ? (
            later.month ??
            (() =>
              json({ items: [photo(3), photo(1), photo(2)] }, etag('"m-b"')))
          )()
        : json({ items: [photo(1), photo(2)] }, etag('"m-a"'));
    },
  });
  return {
    page,
    /** The window gets the focus back, on which the timeline reads itself again. */
    refresh: async () => {
      refreshed = true;
      const before = page.requests.length;
      window.dispatchEvent(new Event("focus"));
      await waitFor(() => {
        expect(page.requests.length).toBeGreaterThan(before);
      });
      await new Promise((resolve) => setTimeout(resolve, 30));
    },
  };
}

const click = async (
  name: string | RegExp,
  within_: HTMLElement = document.body,
) => {
  await fireEvent.click(await within(within_).findByRole("button", { name }));
};
const typeName = async (dialogName: string, label = "Title") => {
  const form = await screen.findByRole("dialog", { name: dialogName });
  await fireEvent.input(within(form).getByRole("textbox", { name: label }), {
    target: { value: "Half a na" },
  });
};
const typed = (dialogName: string) =>
  within(
    screen.getByRole("dialog", { name: dialogName }),
  ).getByRole<HTMLInputElement>("textbox", {
    name: "Title",
  }).value;

const firstPhoto = async (): Promise<HTMLElement> => {
  const [first] = await screen.findAllByRole("option");
  if (!first) throw new Error("expected a photo");
  return first;
};

/** The timeline has been read before Albums is opened, so it is read again on focus. */
const viaTimeline = async (page: ReturnType<typeof open>, path: string) => {
  await screen.findAllByRole("option");
  page.ctx.navigate(path);
};
const places: Record<
  string,
  {
    readonly dialog: string;
    readonly go: (page: ReturnType<typeof open>) => Promise<void>;
  }
> = {
  new_album: {
    dialog: "New album",
    go: async (page) => {
      await viaTimeline(page, ALBUMS_PATH);
      await screen.findByText("Album 1");
      await click(
        "New album",
        await screen.findByRole("region", { name: "Albums" }),
      );
    },
  },
  rename: {
    dialog: "Edit album",
    go: async (page) => {
      await viaTimeline(page, albumPath(album(1).id));
      await chooseAction("Edit album");
    },
  },
  picker_from_the_selection: {
    dialog: "New album",
    go: async () => {
      await screen.findAllByRole("option");
      await click("Select");
      await fireEvent.click(await firstPhoto());
      await click("Add to album");
      await click(
        "New album",
        await screen.findByRole("dialog", { name: "Add to album" }),
      );
    },
  },
  picker_from_the_viewer: {
    dialog: "New album",
    go: async () => {
      await fireEvent.click(await firstPhoto());
      await click("Add to album");
      await click(
        "New album",
        await screen.findByRole("dialog", { name: "Add to album" }),
      );
    },
  },
};
const refreshes: Record<string, Refresh> = {
  new_photos: {},
  no_connection: { list: () => Promise.reject(new TypeError("offline")) },
  a_server_error: { list: () => problem("Down", 503) },
  a_month_that_fails: { month: () => problem("Down", 503) },
};

describe("A half-typed album name", () => {
  for (const [place, { dialog, go }] of Object.entries(places))
    for (const [what, later] of Object.entries(refreshes))
      it(`${place}_keeps_it_through_${what}`, async () => {
        const { page, refresh } = start("/", later);
        await go(page);
        await typeName(dialog);

        await refresh();

        expect(typed(dialog)).toBe("Half a na");
      });
});

describe("The timeline when it reads itself again", () => {
  it.each(["no_connection", "a_server_error"])(
    "keeps_the_photos_through_%s",
    async (what) => {
      const { refresh } = start("/", refreshes[what] ?? {});
      expect(await screen.findAllByRole("option")).toHaveLength(2);

      await refresh();

      expect(screen.getAllByRole("option").length).toBeGreaterThan(1);
    },
  );

  it("shows_the_problem_when_it_is_not_allowed_any_more", async () => {
    const { refresh } = start("/", {
      list: () => problem("Forbidden", 403, "urn:stube:problem:forbidden"),
    });
    await screen.findAllByRole("option");

    await refresh();

    expect(await screen.findByText("Forbidden")).not.toBeNull();
    expect(screen.queryAllByRole("option")).toHaveLength(0);
  });
});
