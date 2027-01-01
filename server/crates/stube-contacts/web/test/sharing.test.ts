import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeAll, expect, test } from "vitest";
import {
  ada,
  added,
  Fake,
  own,
  person,
  problem,
  shop,
  show,
  sound,
  type Shelf,
} from "./fake.ts";

const ANNA = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21";
const BERT = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b22";
const SHARE = "stube:core:share:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b99";

// The sharing panel fetches its body when first drawn. On a busy machine that takes longer than a
// test waits for an element.
beforeAll(async () => {
  await import("../../../../../web/packages/ui/src/SharePanelBody.svelte");
}, 60_000);
afterEach(() => {
  cleanup();
  document.body.replaceChildren();
});

/** "Sailing club" with Ada in it, a household with Anna and Bert, and the core's shares. */
async function start(more: Partial<Shelf> = {}, width = 360) {
  const fake = new Fake({ "shop.vcf": shop });
  fake.put("zoe.vcf", person({ name: "Zoe Example" }), own);
  fake.put("ada.vcf", ada, added);
  fake.books.push({
    id: added,
    kind: "added",
    name: "Sailing club",
    contacts: 1212,
    ...more,
  });
  const me = fake.ctx.session.accountId ?? "";
  const sent: [string, unknown][] = [];
  const of = (subject: string, role = "viewer") => ({
    id: SHARE,
    etag: '"1"',
    subject,
    role,
    object: { id: added, type: "contacts/added", title: "Sailing club" },
    expires_at: null,
    created_at: "2027-03-01T10:00:00Z",
    created_by: more.owner ?? me,
  });
  let shares = more.owner ? [of(me)] : [];
  fake.core = (path, method, body) => {
    if (path === "/api/v1/authz/check") return Response.json({ allowed: true });
    if (path.startsWith("/api/v1/household/members"))
      return Response.json({
        items: [
          { id: me, display_name: "Me", role: "member" },
          { id: ANNA, display_name: "Anna", role: "member" },
          { id: BERT, display_name: "Bert", role: "member" },
        ],
      });
    if (method === "GET")
      return Response.json({ items: shares, next_cursor: null });
    sent.push([method, body]);
    if (method === "DELETE") {
      shares = [];
      return new Response(null, { status: 204 });
    }
    const { subject, role } = body as { subject: string; role: string };
    shares = [of(subject, role)];
    return Response.json(shares[0], { status: 201 });
  };
  const shown = show(fake, width);
  await shown.view.findByRole("option", { name: /Ada/ });
  const dialog = async () => within(await shown.view.findByRole("dialog"));
  return {
    fake,
    sent,
    dialog,
    ...shown,
    /** Chooses this from the menu of the club. */
    pick: async (name: string) => {
      await shown.press("All 3 address books");
      await shown.press("More for Sailing club");
      await fireEvent.click(await shown.view.findByRole("menuitem", { name }));
    },
  };
}
const others = { owner: ANNA, seen_by: "people", can_change: false } as const;

test("names who gains sight and how many", async () => {
  const { fake, container, view, sent, press, pick, dialog } = await start();
  await pick("Share address book");
  const asked = await dialog();
  const who = await asked.findByRole("combobox", { name: "Share with" });
  // Nobody is chosen from the start, least of all everyone.
  await within(who).findByText("Choose a person");
  expect(
    asked.getByRole<HTMLButtonElement>("button", { name: "Share" }).disabled,
  ).toBe(true);
  await fireEvent.click(who);
  expect(
    view
      .getAllByRole("option")
      .slice(-3)
      .map((option) => option.textContent.trim()),
  ).toEqual(["Anna", "Bert", "Everyone in the household"]);
  await fireEvent.click(await view.findByRole("option", { name: "Anna" }));
  asked.getByText(/also includes people who join later/);
  await press("Share");
  await asked.findByText("Anna will see all 1,212 contacts in “Sailing club”.");
  // Only the two answers are left.
  expect(
    asked.getAllByRole("button").map((button) => button.textContent.trim()),
  ).toEqual(["Cancel", "Share"]);
  expect(asked.queryByText(/also includes people who join later/)).toBeNull();
  await sound(container);
  await press("Cancel");
  await fireEvent.click(asked.getByRole("combobox", { name: "Share with" }));
  await fireEvent.click(
    await view.findByRole("option", { name: "Everyone in the household" }),
  );
  await press("Share");
  await asked.findByText(
    "Everyone in your household except guests will see all 1,212 contacts in “Sailing club”, and people who join later too.",
  );
  await press("Cancel");
  await fireEvent.click(asked.getByRole("combobox", { name: "Access" }));
  await fireEvent.click(
    await view.findByRole("option", { name: "Can change" }),
  );
  await press("Share");
  await asked.findByText(
    "Everyone in your household except guests will see and can change all 1,212 contacts in “Sailing club”, and people who join later too.",
  );
  expect(sent).toEqual([]);
  Object.assign(fake.books.at(-1) ?? {}, { seen_by: "household" });
  await fireEvent.click(
    asked.getAllByRole("button", { name: "Share" }).at(-1) ?? document.body,
  );
  await waitFor(() => {
    expect(sent).toHaveLength(1);
  });
  expect(sent[0]?.[1]).toMatchObject({
    object: added,
    audience: "members",
    role: "editor",
  });
  await press("Done");
  await view.findByText(
    "Only you see contacts with a lock. Other people see the rest.",
  );
});

test("says who sees each address book", async () => {
  const { container, view, press, choose, dialog } = await start({
    seen_by: "people",
    people: [ANNA, BERT],
  });
  await press("All 3 address books");
  const asked = await dialog();
  await asked.findByText("You, Anna and Bert");
  asked.getByText("Only you");
  asked.getByText("Everyone in your household except guests");
  await sound(container);
  await press("Done");
  await choose(/Ada/);
  await view.findByText("You, Anna and Bert can see this contact.");
  await press("Move to another address book");
  await press("Continue");
  await view.findByText(/^The others will no longer see this contact/);
});

test("opens without Edit when I can only see it", async () => {
  const { container, view, press, menu, choose, dialog } = await start(others);
  await choose(/Ada/);
  await view.findByText(
    "You and other people can see this contact. You can only look at it.",
  );
  for (const name of ["Edit", "Delete", /^Move to/])
    expect(view.queryByRole("button", { name })).toBeNull();
  await sound(container);
  await press("Back to contacts");
  const places = () =>
    view
      .queryAllByRole("radio")
      .map((radio) => (radio as HTMLInputElement).value);
  await press("New contact");
  await view.findAllByRole("radio");
  expect(places()).not.toContain(added);
  await press("Cancel");
  await menu("Import contacts");
  await view.findAllByRole("radio");
  expect(places()).not.toContain(added);
  await press("Cancel");
  await press("All 3 address books");
  const asked = await dialog();
  await asked.findByText("From Anna, only to look at");
  await press("More for Sailing club");
  await view.findByRole("menuitem", { name: "Leave address book" });
  expect(
    view.queryByRole("menuitem", { name: /Share|Rename|Delete/ }),
  ).toBeNull();
});

test("changes contacts of others, and says who can share them further", async () => {
  const { view, choose } = await start({
    ...others,
    can_change: true,
    people: [ANNA, BERT],
  });
  await choose(/Ada/);
  await view.findByText(
    "You, Anna and Bert can see this contact. Anna can share this address book with more people.",
  );
  await view.findByRole("button", { name: "Edit" });
});

test("clears the list after its share ends", async () => {
  const { fake, view, choose } = await start(others, 1000);
  await choose(/Ada/);
  await view.findByText("Ski hut");
  fake.books.pop();
  fake.cards.delete("ada.vcf");
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(view.queryByText("Ski hut")).toBeNull();
  });
  expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  expect(fake.ctx.route.path).toBe("/");
});

test("leaves an address book of somebody else", async () => {
  const { fake, container, view, sent, press, pick, dialog } =
    await start(others);
  await pick("Leave address book");
  await (
    await dialog()
  ).findByText(
    "You no longer see “Sailing club” and its contacts, also on your phones. Only Anna can share it with you again.",
  );
  await sound(container);
  fake.books.pop();
  fake.cards.delete("ada.vcf");
  await press("Leave address book");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  });
  expect(sent).toEqual([["DELETE", null]]);
  expect(fake.ctx.calls.toast[0]?.message).toBe("Sailing club left");
});

const left = {
  seen_by: "people",
  can_change: false,
  can_take_over: true,
} as const;

test("takes over an address book whose owner has left", async () => {
  const { fake, container, view, press, pick, dialog } = await start(left);
  await press("All 3 address books");
  await view.findByText("Its owner has left, only to look at");
  await press("More for Sailing club");
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Take over address book" }),
  );
  await (
    await dialog()
  ).findByText(
    "Its owner has left. You become its owner, so you can change its contacts, and share, rename and delete it. Nobody else gets or loses access.",
  );
  await sound(container);
  await press("Take over address book");
  await waitFor(() => {
    expect(fake.ctx.calls.toast[0]?.message).toBe("Sailing club is yours now");
  });
  expect(
    fake.requests
      .filter(({ method }) => method === "POST")
      .map(({ url }) => url),
  ).toEqual([
    `/api/contacts/v1/books/${added.slice(added.lastIndexOf(":") + 1)}/take-over`,
  ]);
  await pick("Share address book");
});

test("says that somebody else was faster to take over", async () => {
  const { fake, view, press, pick } = await start(left);
  await pick("Take over address book");
  fake.next.push(() => problem(409));
  await press("Take over address book");
  await view.findByText("This address book has an owner now.");
});

test("says that a deleted one leaves the others too", async () => {
  const { pick, dialog } = await start({ seen_by: "people", people: [ANNA] });
  await pick("Delete");
  await (
    await dialog()
  ).findByText(
    "This deletes the address book with its 1,212 contacts, also on your phones. The others no longer see it. You can restore it for 30 days under More actions, Deleted address books. Then only you see it.",
  );
});

test("says when a contact can no longer be changed", async () => {
  const { fake, view, press, choose, remove } = await start({
    ...others,
    can_change: true,
  });
  await choose(/Ada/);
  await remove();
  fake.next.push(() => problem(403, "Forbidden"));
  await press("Delete contact");
  await view.findByText("You cannot do this any more, so nothing was changed.");
  // The rest of Contacts goes on.
  await view.findByRole("option", { name: /Zoe/ });
  expect(view.queryByText("Forbidden")).toBeNull();
});

const GONE = "This contact is not in the address book any more.";

test.each([360, 900])(
  "a contact that is shared again is not said to be gone (%i px)",
  async (width) => {
    const { fake, view, choose, menu } = await start({ ...others }, width);
    const club = fake.books.at(-1);
    await choose(/Ada/);
    await view.findByText("Ski hut");
    // Its owner takes the sharing back.
    fake.books.pop();
    fake.cards.delete("ada.vcf");
    document.dispatchEvent(new Event("visibilitychange"));
    await view.findByText(GONE);
    const before = fake.requests.length;
    await menu("Refresh");
    // Still gone, so it still says so.
    await waitFor(() => {
      expect(fake.requests.length).toBeGreaterThan(before);
    });
    await view.findByText(GONE);
    if (club) fake.books.push(club);
    fake.put("ada.vcf", ada, added);
    await menu("Refresh");
    await view.findByRole("option", { name: /Ada/ });
    await waitFor(() => {
      expect(view.queryByText(GONE)).toBeNull();
    });
    // The list stays, so nothing that the person does now is interrupted.
    expect(fake.ctx.route.path).toBe("/");
    await choose(/Ada/);
    await view.findByText("Ski hut");
  },
);

test("a contact that is back leaves alone what somebody types", async () => {
  const { fake, view, choose, press, menu, type, value } = await start({}, 900);
  await choose(/Ada/);
  await view.findByText("Ski hut");
  fake.cards.delete("ada.vcf");
  document.dispatchEvent(new Event("visibilitychange"));
  await view.findByText(GONE);
  await press("New contact");
  await type("First name", "Berta");
  fake.put("ada.vcf", ada, added);
  await menu("Refresh");
  await view.findByRole("option", { name: /Ada/ });
  expect(value("First name")).toBe("Berta");
  expect(view.queryByText(GONE)).toBeNull();
});
