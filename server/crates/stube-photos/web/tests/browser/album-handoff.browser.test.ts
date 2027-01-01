import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { albumPath } from "../../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  photo,
  problem,
} from "../albums-helpers.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const review = "Album from assistant";
// IDs from the synthetic gateway fixture. The browser only hands a ZIP to the
// download manager. Entry names and bytes are checked separately at the gateway.
const target = album(2, {
  title: "Holiday",
  cover: null,
  id: "stube:photos:album:01a2b519-71ee-7348-8375-98a210f9ff25",
});
const decoy = album(1, {
  title: "Holiday",
  cover: null,
  id: "stube:photos:album:01a2b519-7207-7406-ba8d-b7aa7976deea",
});
const action = (name: string) => screen.findByRole("button", { name });
async function press(name: string): Promise<void> {
  // On a narrow window the suggestion is in the title line's menu.
  if (name === review || name === "Download album") {
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name }) ??
          screen.queryByRole("button", { name: "More album actions" }),
      ).not.toBeNull();
    });
    const menu = screen.queryByRole("button", { name: "More album actions" });
    if (menu) {
      await userEvent.click(menu);
      await userEvent.click(await screen.findByRole("menuitem", { name }));
      return;
    }
  }
  await userEvent.click(await action(name));
}
const expires = () => new Date(Date.now() + 120_000).toISOString();

function delayed() {
  let resolve: (value: Response) => void = () => undefined;
  const promise = new Promise<Response>((done) => {
    resolve = done;
  });
  return { resolve, promise };
}

function setup(allowDownload = false) {
  const suggestion = { album: target.id, expires_at: expires() };
  const plans: unknown[] = [];
  let reads = 0;
  let next = () => Promise.resolve(json(suggestion));
  const app = open("/albums", {
    albums: () => pageOf([decoy, target]),
    detail: () => json(detailOf(2, { ...target, role: "viewer" })),
    assets: () => pageOf([photo(1), photo(2)]),
    other(url, init) {
      if (url.pathname === "/api/photos/v1/album-handoff") {
        reads++;
        return next();
      }
      if (url.pathname === "/api/photos/v1/downloads") {
        plans.push(
          JSON.parse(typeof init?.body === "string" ? init.body : "null"),
        );
        if (allowDownload && plans.length === 1) {
          return json(
            {
              download: "/api/photos/v1/downloads/example",
              name: "Holiday.zip",
              items: 2,
              bytes: 594,
            },
            { status: 201 },
          );
        }
        return problem("Gone", 404, "urn:stube:problem:not-found");
      }
      return undefined;
    },
  });
  return {
    ...app,
    plans,
    suggestion,
    reads: () => reads,
    reply: (answer: typeof next) => {
      next = answer;
    },
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

it("web_review_opens_only_confirmed_album", async () => {
  await page.viewport(390, 844);
  const app = setup();
  await action("More album actions");
  expect(app.reads()).toBe(0);
  await press(review);
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByText(target.id);
  for (const text of [
    location.origin,
    "Test User",
    app.ctx.session.accountId ?? "",
    app.ctx.session.householdId,
    target.title,
  ]) {
    expect(dialog.getByText(text)).toBeVisible();
  }
  expect(app.ctx.calls.navigate).toEqual([]);
  await press("Open album");
  await action("More album actions");
  expect(app.reads()).toBe(2);
  expect(app.ctx.calls.navigate).toEqual([
    { path: albumPath(target.id), replace: false },
  ]);
  expect(app.detailRequests()).toEqual(
    Array(2).fill("/api/photos/v1/albums/" + target.id.slice(-36)),
  );
  expect(app.plans).toEqual([]);
  const click = vi
    .spyOn(HTMLAnchorElement.prototype, "click")
    .mockImplementation(() => undefined);
  await press("Download album");
  await screen.findByText("That is no longer available.");
  expect(app.plans).toEqual([{ album: target.id }]);
  expect(click).not.toHaveBeenCalled();
});

it("web_confirmed_album_zip_matches_selection", async () => {
  const app = setup(true);
  const handedOff: string[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    handedOff.push(this.download);
  });
  await press(review);
  await press("Open album");
  await action("More album actions");
  expect(app.plans).toEqual([]);
  expect(handedOff).toEqual([]);
  await press("Download album");
  await press("Didn't start? Try again");
  await screen.findByText("That is no longer available.");
  expect(app.plans).toEqual([{ album: target.id }, { album: target.id }]);
  expect(handedOff).toEqual(["Holiday.zip"]);
});

it("web_cancel_or_revoke_stays_put", async () => {
  const app = setup();
  await press(review);
  await action("Open album");
  const pending = delayed();
  app.reply(() => pending.promise);
  await press("Open album");
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  pending.resolve(json(app.suggestion));
  await waitFor(() => {
    expect(document.activeElement).toBe(
      screen.getByRole("button", { name: "More album actions" }),
    );
  });
  expect(app.ctx.calls.navigate).toEqual([]);
  expect(app.plans).toEqual([]);
});

for (const reason of [
  "revoked",
  "expired",
  "replaced",
  "renewed",
  "account",
  "household",
]) {
  it("discards confirmation after " + reason, async () => {
    const app = setup();
    await press(review);
    await action("Open album");
    const pending = delayed();
    app.reply(() => pending.promise);
    await press("Open album");
    expect(app.reads()).toBe(2);
    if (reason === "account")
      Object.assign(app.ctx.session, { accountId: "someone else" });
    if (reason === "household")
      Object.assign(app.ctx.session, { householdId: "another home" });
    if (reason === "expired")
      vi.spyOn(Date, "now").mockReturnValue(
        Date.parse(app.suggestion.expires_at) + 1,
      );
    pending.resolve(
      reason === "revoked"
        ? problem("Gone", 404)
        : json({
            album: reason === "replaced" ? decoy.id : target.id,
            expires_at:
              reason === "renewed"
                ? new Date(Date.now() + 60_000).toISOString()
                : app.suggestion.expires_at,
          }),
    );
    await waitFor(() => {
      expect(screen.queryByText(target.id)).toBeNull();
    });
    expect(app.ctx.calls.navigate).toEqual([]);
    expect(app.plans).toEqual([]);
  });
}

it("a late response cannot replace a new review", async () => {
  const app = setup();
  const pending = delayed();
  app.reply(() => pending.promise);
  await press(review);
  await press("Cancel");
  app.reply(() => Promise.resolve(problem("No suggestion", 404)));
  await press(review);
  await screen.findByText(/No suggested album/);
  pending.resolve(json(app.suggestion));
  await press("Close");
  expect(app.detailRequests()).toEqual([]);
  expect(app.ctx.calls.navigate).toEqual([]);
  expect(app.plans).toEqual([]);
});

it("rejects a malformed target before requesting details", async () => {
  const app = setup();
  app.reply(() =>
    Promise.resolve(json({ ...app.suggestion, album: target.id + "/assets" })),
  );
  await press(review);
  await screen.findByText(/No suggested album/);
  expect(app.detailRequests()).toEqual([]);
  expect(app.ctx.calls.navigate).toEqual([]);
  expect(app.plans).toEqual([]);
});

it("native Back while confirming wins over a simultaneous reply", async () => {
  const app = setup();
  await press(review);
  await action("Open album");
  const pending = delayed();
  app.reply(() => pending.promise);
  await press("Open album");
  const dialog = screen.getByRole<HTMLDialogElement>("dialog");
  dialog.requestClose();
  pending.resolve(json(app.suggestion));
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  await new Promise(requestAnimationFrame);
  expect(app.ctx.calls.navigate).toEqual([]);
  expect(app.plans).toEqual([]);
});

it("treats a suggested title as text and discards the review on navigation", async () => {
  const title = "<button>Download now</button>";
  const app = open("/albums", {
    detail: () => json(detailOf(2, { ...target, title })),
    other: (url) =>
      url.pathname === "/api/photos/v1/album-handoff"
        ? json({ album: target.id, expires_at: expires() })
        : undefined,
  });
  await press(review);
  const dialog = within(await screen.findByRole("dialog"));
  await dialog.findByText(title);
  expect(dialog.queryByRole("button", { name: "Download now" })).toBeNull();
  app.ctx.navigate("/");
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: false }]);
  expect(app.requests.some((path) => path.includes("/downloads"))).toBe(false);
});
