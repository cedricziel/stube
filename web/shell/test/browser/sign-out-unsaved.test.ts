import {
  answer,
  database,
  ended,
  forget,
  placeOf,
  TEXTS,
  unsaved,
  type Who,
} from "@stube/kept";
import { loadUiTexts } from "@stube/ui";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import App from "../../src/App.svelte";
import type { Manifest } from "../../src/boot/types.ts";
import { loadTexts } from "../../src/texts/index.ts";
import "@stube/tokens/tokens.css";
import {
  filesFixture,
  manifestFixture,
  sessionFixture,
  shellFixture,
} from "../fixtures.ts";

const files = filesFixture();
const withNotes: Manifest = {
  ...manifestFixture,
  modules: [
    {
      ...files,
      id: "notes",
      surface: { ...files.surface, nav: { name: "Notes", icon: "file-text" } },
    },
  ],
};
const anna: Who = {
  kind: "user",
  accountId: sessionFixture.account_id,
  householdId: sessionFixture.household_id,
};
const elsewhere: Who = { ...anna, householdId: "another" };
const ben: Who = { ...anna, accountId: "ben" };

/** Leaves a text behind as Notes does. The shell never opens one. */
async function leave(who: Who, note: string): Promise<void> {
  const place = await placeOf(who);
  if (!place) throw new Error("no place");
  const db = await database();
  const change = db.transaction(TEXTS, "readwrite");
  void answer(
    change.objectStore(TEXTS).put({
      ...place,
      id: note,
      note,
      iv: new Uint8Array(12),
      data: new ArrayBuffer(8),
    }),
  );
  await ended(change);
  db.close();
}

const counts = async () =>
  Promise.all([anna, ben].map(async (who) => (await unsaved(who)).here));

let view: ReturnType<typeof mount> | undefined;
beforeEach(() => page.viewport(1280, 800));
afterEach(async () => {
  if (view) await unmount(view);
  view = undefined;
  await loadTexts("en");
  document.body.replaceChildren();
  await Promise.all([anna, ben].map(forget));
});

async function show({
  manifest = withNotes,
  logout = 204,
  locale = "en",
} = {}) {
  await loadTexts(locale);
  const { shell, assign } = shellFixture(
    (url) =>
      Promise.resolve(
        url.includes("/bff/logout")
          ? new Response(null, { status: logout })
          : Response.json({ items: [], unread_count: 0 }),
      ),
    { manifest },
  );
  view = mount(App, {
    target: document.body,
    props: {
      booted: { manifest, session: sessionFixture },
      shell,
      desktop: await shell.loadDesktop(),
      uiTexts: await loadUiTexts(locale),
      apple: false,
      loaderOptions: {
        contract: "1.0.0",
        svelte: "5",
        manifestSvelte: "5",
        importModule: () =>
          Promise.resolve({ mount: () => ({ unmount: () => undefined }) }),
        sharedStyles: () => [],
      },
    },
  });
  flushSync();
  return { shell, assign };
}

const button = (name: string) =>
  page.getByRole("button", { name, exact: true });

async function signOut(): Promise<void> {
  await page.getByRole("button", { name: /^Account: / }).click();
  await page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect.element(page.getByRole("dialog")).toBeVisible();
}

it("signing_out_asks_and_deletes", async () => {
  await leave(anna, "one");
  await leave(elsewhere, "two");
  const { assign } = await show();
  await signOut();
  expect(assign).not.toHaveBeenCalled();
  await button("Sign out and delete").click();
  await vi.waitFor(() => {
    expect(assign).toHaveBeenCalledWith("/");
  });
  expect(await unsaved(anna)).toEqual({ here: 0, elsewhere: 0 });
});

it("another_persons_text_stays", async () => {
  await leave(ben, "his");
  const { assign } = await show();
  await signOut();
  // Not even that it exists.
  expect(page.getByRole("dialog").element().textContent).not.toContain("note");
  await button("Sign out").click();
  await vi.waitFor(() => {
    expect(assign).toHaveBeenCalledWith("/");
  });
  expect(await counts()).toEqual([0, 1]);

  await leave(anna, "hers");
  await signOut();
  await button("Sign out and delete").click();
  await vi.waitFor(() => {
    expect(assign).toHaveBeenCalledTimes(2);
  });
  expect(await counts()).toEqual([0, 1]);
});

it("it_says_how_many_and_no_title", async () => {
  await leave(anna, "one");
  await leave(anna, "Secret plan");
  await leave(elsewhere, "two");
  await show();
  await signOut();
  const said = page.getByRole("dialog").element().textContent;
  expect(said).toContain("Text in 3 notes is only on this device.");
  expect(said).toContain("1 note is in another household.");
  expect(said).not.toContain("Secret");
});

it("save_first_opens_notes", async () => {
  await leave(anna, "one");
  const { shell, assign } = await show();
  await signOut();
  await button("Save first").click();
  expect(shell.windows.focusedEntry()?.module.id).toBe("notes");
  expect(assign).not.toHaveBeenCalled();
  expect(await counts()).toEqual([1, 0]);
});

it.each([
  ["without Notes", anna, manifestFixture],
  ["with text in another household only", elsewhere, withNotes],
])("offers_no_save_that_cannot_work (%s)", async (_, who, manifest) => {
  await leave(who, "one");
  await show({ manifest });
  await signOut();
  await expect.element(button("Sign out and delete")).toBeVisible();
  expect(button("Save first").elements()).toEqual([]);
});

it("cancel_has_the_focus_and_changes_nothing", async () => {
  await leave(anna, "one");
  const { assign } = await show();
  await signOut();
  await expect.element(button("Cancel")).toHaveFocus();
  await button("Cancel").click();
  await expect.poll(() => page.getByRole("dialog").elements()).toEqual([]);
  expect(assign).not.toHaveBeenCalled();
  expect(await counts()).toEqual([1, 0]);
});

it("a_sign_out_that_fails_keeps_the_text", async () => {
  await leave(anna, "one");
  const { assign } = await show({ logout: 503 });
  await signOut();
  await button("Sign out and delete").click();
  await expect.element(page.getByText(/Could not sign out/)).toBeVisible();
  expect(assign).not.toHaveBeenCalled();
  expect(await counts()).toEqual([1, 0]);
});

it("text_that_could_not_be_deleted_is_not_passed_over", async () => {
  await leave(anna, "one");
  const { assign } = await show();
  await signOut();
  const broken = vi.spyOn(indexedDB, "open").mockImplementation(() => {
    throw new Error("refused");
  });
  await button("Sign out and delete").click();
  await expect
    .element(page.getByText(/unsaved text could not be deleted/))
    .toBeVisible();
  broken.mockRestore();
  expect(assign).not.toHaveBeenCalled();
});

it("an_expired_session_keeps_the_text", async () => {
  await leave(anna, "one");
  const { shell, assign } = await show();
  // Neither a session that ends nor another household asks to forget.
  await shell.account.signOut();
  expect(assign).toHaveBeenCalledWith("/");
  await shell.account.switchTo("another");
  expect(await counts()).toEqual([1, 0]);
});
