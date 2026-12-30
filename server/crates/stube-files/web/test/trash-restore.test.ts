import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { pathId } from "../src/api.ts";
import { mount } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folderId,
  node,
  problem,
} from "./fixtures.ts";

const OLD = folderId(60);
const TRASH = "GET /api/files/v1/spaces/sp_family/trash?limit=200";
const page = (...items: readonly unknown[]) => ({
  items,
  next_cursor: null,
});
const restoreKey = (id: string) =>
  `POST /api/files/v1/trash/${pathId(id)}/restore`;
const item = (
  id: string,
  name: string,
  parent: string | null | undefined = OLD,
) => ({
  ...node(id, name),
  parent,
  original_path: "Old/",
  trashed_at: "2026-12-01T09:00:00Z",
  trashed_by: null,
  purge_at: "2026-12-31T09:00:00Z",
});
const restored = (
  entry: ReturnType<typeof item>,
  name = entry.name,
  parent = entry.parent,
) => Response.json({ ...entry, name, parent });
const itemAt = (
  id: string,
  name: string,
  parent: string | null | undefined,
  path: string,
) => ({ ...item(id, name, parent), original_path: path });
const withAncestors = <T extends object>(
  entry: T,
  original_ancestor_ids: readonly string[],
) => ({ ...entry, original_ancestor_ids });

const keyOf = (request: Request): string =>
  new Headers(request.headers).get("idempotency-key") ?? "";

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(api: Record<string, unknown> = {}) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: "/trash/sp_family",
    api: {
      ...SPACES,
      "POST /api/v1/authz/check": { allowed: true },
      ...api,
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}
const row = (el: HTMLElement, name: string): HTMLElement => {
  const found = [...el.querySelectorAll<HTMLElement>("[data-entry]")].find(
    (entry) => entry.textContent.includes(name),
  );
  if (!found) throw new Error(`no row ${name}`);
  return found;
};
const choose = (el: HTMLElement, name: string): void => {
  fireEvent.click(row(el, name));
};
const restoreButton = (el: HTMLElement): HTMLElement =>
  within(el).getByRole("button", { name: "Restore" });
const ready = (el: HTMLElement) =>
  waitFor(() => {
    expect(restoreButton(el).getAttribute("aria-busy")).toBeNull();
  });

const selected = (el: HTMLElement, name: string): string | null =>
  row(el, name).closest("[role=option]")?.getAttribute("aria-selected") ?? null;
const pick = (el: HTMLElement, names: readonly string[]): void => {
  names.forEach((name, i) => {
    fireEvent.click(row(el, name), { ctrlKey: i > 0 });
  });
};

describe("Restoring one item from the trash", () => {
  it("restores_a_selected_item_and_reports_the_returned_name_and_destination", async () => {
    const renamed = item(fileId(63), "old.txt");
    const fallback = item(fileId(64), "move.txt");
    const unknown = item(fileId(65), "noparent.txt", null);
    const calls: Request[] = [];
    const checked: { permission: string; object: string }[] = [];
    const { el, ctx } = open({
      [TRASH]: { items: [renamed, fallback, unknown], next_cursor: null },
      "POST /api/v1/authz/check": async (request: Request) => {
        checked.push(
          (await request.json()) as { permission: string; object: string },
        );
        return Response.json({ allowed: true });
      },
      [restoreKey(renamed.id)]: (request: Request) => {
        calls.push(request);
        return restored(renamed, "old (1).txt", OLD);
      },
      [restoreKey(fallback.id)]: () => restored(fallback, fallback.name, HOME),
      [restoreKey(unknown.id)]: () => restored(unknown, unknown.name, OLD),
    });
    await waitFor(() => row(el, "old.txt"));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(checked).toEqual([]);
    choose(el, "old.txt");
    await ready(el);
    expect(checked).toEqual([{ permission: "delete", object: renamed.id }]);
    expect(
      within(el).getByRole("toolbar", { name: "Trash selection" }),
    ).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "old.txt restored as old (1).txt in its previous folder.",
      );
    });
    expect(await calls[0]?.json()).toEqual({});
    expect(keyOf(calls[0] ?? new Request("http://stube.test"))).not.toBe("");

    for (const [name, message] of [
      [
        "move.txt",
        "move.txt restored to the main folder instead of its previous folder.",
      ],
      ["noparent.txt", "noparent.txt restored."],
    ] as const) {
      choose(el, name);
      await ready(el);
      fireEvent.click(restoreButton(el));
      await waitFor(() => {
        expect(ctx.calls.toast.at(-1)?.message).toBe(message);
      });
    }
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
      const place = el.querySelector(".place");
      expect(place).not.toBeNull();
      expect(document.activeElement).toBe(place);
    });
  });

  it("hides_restore_without_delete_and_shows_server_refusals_with_a_fresh_key", async () => {
    const viewer = item(fileId(66), "viewer.txt");
    let answerViewer: ((response: Response) => void) | undefined;
    const hidden = open({
      [TRASH]: { items: [viewer], next_cursor: null },
      "POST /api/v1/authz/check": () =>
        new Promise<Response>((resolve) => {
          answerViewer = resolve;
        }),
    });
    await waitFor(() => row(hidden.el, "viewer.txt"));
    choose(hidden.el, "viewer.txt");
    await waitFor(() => {
      expect(answerViewer).toBeDefined();
    });
    expect(
      within(hidden.el).queryByRole("button", { name: "Restore" }),
    ).toBeNull();
    answerViewer?.(Response.json({ allowed: false }));
    await waitFor(() => {
      expect(
        within(hidden.el).getByText("You can’t restore this item."),
      ).toBeTruthy();
    });
    expect(
      within(hidden.el).queryByRole("button", { name: "Restore" }),
    ).toBeNull();

    const denied = item(fileId(67), "denied.txt");
    const readonly = item(fileId(68), "readonly.txt");
    const keys: string[] = [];
    let tries = 0;
    const { el, ctx } = open({
      [TRASH]: { items: [denied, readonly], next_cursor: null },
      [restoreKey(denied.id)]: (request: Request) => {
        keys.push(keyOf(request));
        tries += 1;
        return tries === 1
          ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
          : restored(denied);
      },
      [restoreKey(readonly.id)]: () =>
        problem(403, "urn:stube:problem:files:read-only", "Read-only"),
    });
    await waitFor(() => row(el, "denied.txt"));
    choose(el, "denied.txt");
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "denied.txt could not be restored: you don't have permission to restore it.",
      );
    });
    expect(row(el, "denied.txt")).toBeTruthy();
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")?.textContent).toContain(
        "readonly.txt",
      );
    });
    expect(keys[1]).not.toBe(keys[0]);
    choose(el, "readonly.txt");
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "readonly.txt could not be restored: the destination folder is read-only.",
      );
    });
  });

  it("offers_a_retry_when_the_delete_check_fails", async () => {
    const entry = item(fileId(73), "retry-check.txt");
    let tries = 0;
    const { el } = open({
      [TRASH]: { items: [entry], next_cursor: null },
      "POST /api/v1/authz/check": () => {
        tries += 1;
        return tries === 1
          ? problem(503, "urn:stube:problem:unavailable", "Not now")
          : Response.json({ allowed: true });
      },
    });
    await waitFor(() => row(el, "retry-check.txt"));
    choose(el, "retry-check.txt");
    const retry = await waitFor(() =>
      within(el).getByRole("button", { name: "Try again" }),
    );
    expect(within(el).queryByRole("button", { name: "Restore" })).toBeNull();
    fireEvent.click(retry);
    await waitFor(() => {
      expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
    });
  });

  it("blocks_duplicate_presses_reuses_keys_for_uncertain_answers_and_drops_gone_items", async () => {
    const entry = item(fileId(71), "retry.txt");
    const gone = item(fileId(72), "gone.txt");
    const keys: string[] = [];
    let firstReject: ((error: unknown) => void) | undefined;
    let tries = 0;
    const { el, ctx } = open({
      [TRASH]: { items: [entry, gone], next_cursor: null },
      [restoreKey(entry.id)]: (request: Request) => {
        keys.push(keyOf(request));
        tries += 1;
        if (tries === 1)
          return new Promise<Response>((_, reject) => {
            firstReject = reject;
          });
        if (tries === 2)
          return problem(409, "urn:stube:problem:conflict", "Conflict");
        return restored(entry);
      },
      [restoreKey(gone.id)]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found"),
    });
    await waitFor(() => row(el, "retry.txt"));
    choose(el, "retry.txt");
    await ready(el);
    const button = restoreButton(el);
    fireEvent.click(button);
    fireEvent.click(button);
    await waitFor(() => {
      expect(keys).toHaveLength(1);
      expect(firstReject).toBeDefined();
    });
    firstReject?.(new Error("offline"));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "retry.txt could not be restored: check the connection and try again.",
      );
    });
    expect(row(el, "retry.txt")).toBeTruthy();
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(keys).toHaveLength(2);
    });
    expect(keys[1]).toBe(keys[0]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(keys).toHaveLength(3);
      expect(el.querySelector("[data-entry]")?.textContent).toContain(
        "gone.txt",
      );
    });
    expect(keys[2]).toBe(keys[0]);

    choose(el, "gone.txt");
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(
        [...el.querySelectorAll("[data-entry]")].some((entry) =>
          entry.textContent.includes("gone.txt"),
        ),
      ).toBe(false);
    });
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "gone.txt is not in the trash any more.",
    );
  });

  it("ignores_a_restore_answer_after_leaving_the_trash", async () => {
    const entry = item(fileId(92), "late.txt");
    let aborted = false;
    let finish: ((response: Response) => void) | undefined;
    const { el, ctx } = open({
      [TRASH]: { items: [entry], next_cursor: null },
      "GET /api/v1/shares?subject=me&limit=200": {
        items: [],
        next_cursor: null,
      },
      [restoreKey(entry.id)]: (request: Request) => {
        request.signal.addEventListener("abort", () => {
          aborted = true;
        });
        return new Promise<Response>((resolve) => {
          finish = resolve;
        });
      },
    });
    await waitFor(() => row(el, "late.txt"));
    choose(el, "late.txt");
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(finish).toBeDefined();
    });
    ctx.navigate("/shared");
    await waitFor(() => {
      expect(within(el).getByText("Nothing is shared with you")).toBeTruthy();
    });
    expect(aborted).toBe(true);
    finish?.(restored(entry));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(ctx.calls.toast).toEqual([]);
    expect(el.textContent).not.toContain("late.txt");
  });

  it("restores_selected_items_from_the_visible_action", async () => {
    const one = item(fileId(61), "one.txt");
    const two = item(fileId(62), "two.txt");
    const calls: Request[] = [];
    const answer = (entry: typeof one) => (request: Request) => {
      calls.push(request);
      return restored(entry);
    };
    const { el, ctx } = open({
      [TRASH]: page(one, two),
      [restoreKey(one.id)]: answer(one),
      [restoreKey(two.id)]: answer(two),
    });
    await waitFor(() => row(el, "one.txt"));
    pick(el, ["one.txt", "two.txt"]);
    await ready(el);
    expect(
      within(el).getByRole("toolbar", { name: "Trash selection" }),
    ).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);

    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(calls).toHaveLength(2);
    expect(await Promise.all(calls.map((call) => call.json()))).toEqual([
      {},
      {},
    ]);
    expect(new Set(calls.map(keyOf)).size).toBe(2);
    expect(ctx.calls.toast.at(-1)?.message).toBe("2 items restored.");
  });

  it("reports_each_mixed_restored_name_and_known_location_in_a_batch", async () => {
    const renamed = item(fileId(190), "report.pdf");
    const fallback = item(fileId(191), "move.txt");
    const renamedBack = item(fileId(192), "old.txt");
    const unknown = item(fileId(193), "noparent.txt", null);
    const ordinary = item(fileId(194), "ok.txt");
    const { el, ctx } = open({
      [TRASH]: page(renamed, fallback, renamedBack, unknown, ordinary),
      [restoreKey(renamed.id)]: () => restored(renamed, "report (1).pdf", HOME),
      [restoreKey(fallback.id)]: () => restored(fallback, fallback.name, HOME),
      [restoreKey(renamedBack.id)]: () =>
        restored(renamedBack, "old (1).txt", OLD),
      [restoreKey(unknown.id)]: () => restored(unknown),
      [restoreKey(ordinary.id)]: () => restored(ordinary),
    });
    await waitFor(() => row(el, "report.pdf"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const message = ctx.calls.toast.at(-1)?.message ?? "";
      for (const sentence of [
        "report.pdf restored as report (1).pdf in the main folder instead of its previous folder.",
        "move.txt restored to the main folder instead of its previous folder.",
        "old.txt restored as old (1).txt in its previous folder.",
        "noparent.txt restored.",
        "ok.txt restored to its previous folder.",
      ])
        expect(message).toContain(sentence);
      expect(message).not.toContain("5 items restored.");
      expect(message).not.toContain("New names:");
    });
  });

  it("shows_try_again_for_a_failed_check_while_a_sibling_lookup_is_pending", async () => {
    const blocked = item(fileId(196), "blocked-check.txt");
    const paused = item(fileId(197), "paused-check.txt");
    let blockedTries = 0;
    let pausedTries = 0;
    let finishPaused: ((response: Response) => void) | undefined;
    const { el } = open({
      [TRASH]: page(blocked, paused),
      "POST /api/v1/authz/check": async (request: Request) => {
        const body = (await request.json()) as { object: string };
        if (body.object === blocked.id) {
          blockedTries += 1;
          return blockedTries === 1
            ? problem(503, "urn:stube:problem:unavailable", "Not now")
            : Response.json({ allowed: true });
        }
        pausedTries += 1;
        return new Promise<Response>((resolve) => {
          finishPaused = resolve;
        });
      },
    });
    await waitFor(() => row(el, "blocked-check.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await waitFor(() => {
      expect(pausedTries).toBe(1);
      expect(finishPaused).toBeDefined();
      expect(
        within(el).getByRole("button", { name: "Try again" }),
      ).toBeTruthy();
    });
    const retry = within(el).getByRole("button", { name: "Try again" });
    fireEvent.click(retry);
    await waitFor(() => {
      expect(blockedTries).toBe(2);
    });
    expect(pausedTries).toBe(1);
    expect(within(el).queryByRole("button", { name: "Try again" })).toBeNull();
    finishPaused?.(Response.json({ allowed: true }));
    await waitFor(() => {
      expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
    });
    expect(pausedTries).toBe(1);
    expect(blockedTries).toBe(2);
    expect(within(el).queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("reports_a_partial_batch_and_removes_an_item_that_is_gone", async () => {
    const ok = item(fileId(68), "ok.txt");
    const refused = item(fileId(69), "no.txt");
    const gone = item(fileId(70), "gone.txt");
    const { el, ctx } = open({
      [TRASH]: page(ok, refused, gone),
      [restoreKey(ok.id)]: () => restored(ok),
      [restoreKey(refused.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(gone.id)]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found"),
    });
    await waitFor(() => row(el, "ok.txt"));
    pick(el, ["ok.txt", "no.txt"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "no.txt could not be restored: you don't have permission to restore it.",
      );
    });
    expect(ctx.calls.toast[0]?.message).toBe(
      "ok.txt restored to its previous folder.",
    );
    expect(el.querySelector("[data-entry]")?.textContent).toContain("no.txt");
    expect(selected(el, "no.txt")).toBe("true");

    await ready(el);
    pick(el, ["gone.txt"]);
    await waitFor(() => {
      expect(selected(el, "gone.txt")).toBe("true");
    });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(
        [...el.querySelectorAll("[data-entry]")].some((entry) =>
          entry.textContent.includes("gone.txt"),
        ),
      ).toBe(false);
    });
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "gone.txt is not in the trash any more.",
    );
  });

  it("resets_trash_state_between_places", async () => {
    const first = item(fileId(96), "old-place.txt");
    const second = item(fileId(97), "new-place.txt");
    let answerFirst: ((response: Response) => void) | undefined;
    const { el, ctx } = open({
      [TRASH]: page(first),
      "GET /api/files/v1/spaces/sp_home/trash?limit=200": page(second),
      "POST /api/v1/authz/check": async (request: Request) => {
        const body = (await request.json()) as { object: string };
        if (body.object === first.id)
          return new Promise<Response>((resolve) => {
            answerFirst = resolve;
          });
        return Response.json({ allowed: true });
      },
    });
    await waitFor(() => row(el, "old-place.txt"));
    pick(el, ["old-place.txt"]);
    await waitFor(() => {
      expect(answerFirst).toBeDefined();
    });
    ctx.navigate("/trash/sp_home");
    await waitFor(() => row(el, "new-place.txt"));
    expect(el.querySelector('[data-entry="' + first.id + '"]')).toBeNull();
    pick(el, ["new-place.txt"]);
    await waitFor(() => {
      expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
    });
    answerFirst?.(Response.json({ allowed: true }));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
    expect(el.querySelector('[data-entry="' + second.id + '"]')).toBeTruthy();
  });

  it("restores_at_most_four_items_at_once", async () => {
    const entries = Array.from({ length: 10 }, (_, i) =>
      item(fileId(80 + i), `file-${String(i)}.txt`),
    );
    let active = 0;
    let most = 0;
    const handlers = Object.fromEntries(
      entries.map((entry) => [
        restoreKey(entry.id),
        async () => {
          active += 1;
          most = Math.max(most, active);
          await new Promise((resolve) => setTimeout(resolve, 10));
          active -= 1;
          return restored(entry);
        },
      ]),
    );
    const { el } = open({ [TRASH]: page(...entries), ...handlers });
    await waitFor(() => row(el, "file-0.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(most).toBeGreaterThan(1);
    expect(most).toBeLessThanOrEqual(4);
  });

  it("restores_a_selected_parent_before_its_trashed_child", async () => {
    const parent = item(folderId(90), "Old folder", HOME);
    const child = item(fileId(91), "inside.txt", parent.id);
    const order: string[] = [];
    let finishParent: ((response: Response) => void) | undefined;
    const { el } = open({
      [TRASH]: page(child, parent),
      [restoreKey(parent.id)]: () => {
        order.push("parent");
        return new Promise<Response>((resolve) => {
          finishParent = resolve;
        });
      },
      [restoreKey(child.id)]: () => {
        order.push("child");
        return restored(child, child.name, parent.id);
      },
    });
    await waitFor(() => row(el, "inside.txt"));
    pick(el, ["inside.txt", "Old folder"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(order).toEqual(["parent"]);
      expect(finishParent).toBeDefined();
    });
    finishParent?.(restored(parent, parent.name, HOME));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(order).toEqual(["parent", "child"]);
  });

  it("skips_children_when_a_selected_parent_fails_and_continues_independent_rows", async () => {
    const parent = itemAt(folderId(110), "FolderA", HOME, "Old/");
    const direct = itemAt(fileId(111), "direct.txt", parent.id, "Old/FolderA/");
    const indirect = itemAt(
      fileId(112),
      "indirect.txt",
      folderId(113),
      "Old/FolderA/B/",
    );
    const independent = itemAt(
      fileId(114),
      "independent.txt",
      HOME,
      "Elsewhere/",
    );
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(indirect, parent, direct, independent),
      [restoreKey(parent.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(direct.id)]: () => {
        calls.push("direct");
        return restored(direct);
      },
      [restoreKey(indirect.id)]: () => {
        calls.push("indirect");
        return restored(indirect);
      },
      [restoreKey(independent.id)]: () => {
        calls.push("independent");
        return restored(independent);
      },
    });
    await waitFor(() => row(el, "FolderA"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toContain(
        "2 items were not restored because their parent folder could not be restored.",
      );
    });
    expect(calls).toEqual(["independent"]);
    for (const name of ["FolderA", "direct.txt", "indirect.txt"]) {
      expect(selected(el, name)).toBe("true");
    }
    expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
  });

  it("restores_parent_folder_before_child_folder_when_list_order_is_reversed", async () => {
    const parent = itemAt(folderId(150), "Parent", HOME, "Old/");
    const child = itemAt(folderId(151), "Child", parent.id, "Old/Parent/");
    const order: string[] = [];
    let finishParent: ((response: Response) => void) | undefined;
    const { el } = open({
      [TRASH]: page(child, parent),
      [restoreKey(parent.id)]: () => {
        order.push("parent");
        return new Promise<Response>((resolve) => {
          finishParent = resolve;
        });
      },
      [restoreKey(child.id)]: () => {
        order.push("child");
        return restored(child, child.name, parent.id);
      },
    });
    await waitFor(() => row(el, "Child"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(order).toEqual(["parent"]);
      expect(finishParent).toBeDefined();
    });
    finishParent?.(restored(parent, parent.name, HOME));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(order).toEqual(["parent", "child"]);
  });

  it("restores_parent_folder_before_indirect_descendant_folder_when_list_order_is_reversed", async () => {
    const parent = itemAt(folderId(152), "FolderA", HOME, "Old/");
    const child = itemAt(
      folderId(153),
      "Deep",
      folderId(154),
      "Old/FolderA/Sub/",
    );
    const order: string[] = [];
    let finishParent: ((response: Response) => void) | undefined;
    const { el } = open({
      [TRASH]: page(child, parent),
      [restoreKey(parent.id)]: () => {
        order.push("parent");
        return new Promise<Response>((resolve) => {
          finishParent = resolve;
        });
      },
      [restoreKey(child.id)]: () => {
        order.push("child");
        return restored(child, child.name, child.parent);
      },
    });
    await waitFor(() => row(el, "Deep"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(order).toEqual(["parent"]);
      expect(finishParent).toBeDefined();
    });
    finishParent?.(restored(parent, parent.name, HOME));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(order).toEqual(["parent", "child"]);
  });

  it("restores_direct_child_folder_of_successful_same_path_folder_when_its_twin_fails", async () => {
    const failedTwin = itemAt(folderId(155), "FolderA", HOME, "Old/");
    const okTwin = itemAt(folderId(156), "FolderA", HOME, "Old/");
    const child = itemAt(folderId(157), "Child", okTwin.id, "Old/FolderA/");
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(failedTwin, okTwin, child),
      [restoreKey(failedTwin.id)]: () => {
        calls.push("failed");
        return problem(403, "urn:stube:problem:forbidden", "Forbidden");
      },
      [restoreKey(okTwin.id)]: () => {
        calls.push("ok");
        return restored(okTwin);
      },
      [restoreKey(child.id)]: () => {
        calls.push("child");
        return restored(child, child.name, okTwin.id);
      },
    });
    await waitFor(() => row(el, "Child"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(calls).toEqual(["failed", "ok", "child"]);
      expect(el.querySelector(`[data-entry="${child.id}"]`)).toBeNull();
      expect(el.querySelector(`[data-entry="${okTwin.id}"]`)).toBeNull();
      expect(el.querySelector(`[data-entry="${failedTwin.id}"]`)).toBeTruthy();
    });
    expect(ctx.calls.toast.at(-1)?.message).toBe(
      "FolderA could not be restored: you don't have permission to restore it.",
    );
  });

  it("ignores_exact_legacy_parent_path_when_the_parent_id_is_a_different_live_folder", async () => {
    const oldA = itemAt(folderId(177), "A", HOME, "Old/");
    const direct = itemAt(fileId(179), "new.txt", folderId(178), "Old/A/");
    const indirect = itemAt(
      fileId(180),
      "deep.txt",
      folderId(181),
      "Old/A/Sub/",
    );
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(oldA, direct, indirect),
      [restoreKey(oldA.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(direct.id)]: () => {
        calls.push("direct");
        return restored(direct);
      },
      [restoreKey(indirect.id)]: () => {
        calls.push("indirect");
        return restored(indirect);
      },
    });
    await waitFor(() => row(el, "new.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "A could not be restored: you don't have permission to restore it. deep.txt was not restored because its parent folder could not be restored.",
      );
      expect(el.querySelector(`[data-entry="${direct.id}"]`)).toBeNull();
      expect(el.querySelector(`[data-entry="${indirect.id}"]`)).toBeTruthy();
    });
    expect(calls).toEqual(["direct"]);
    expect(selected(el, "deep.txt")).toBe("true");
  });

  it("restores_same_path_nested_indirect_descendant_using_ancestor_ids", async () => {
    const sub = folderId(162);
    const failedTwin = withAncestors(
      itemAt(folderId(160), "FolderA", HOME, "Old/"),
      [HOME],
    );
    const okTwin = withAncestors(
      itemAt(folderId(161), "FolderA", HOME, "Old/"),
      [HOME],
    );
    const nested = withAncestors(
      itemAt(folderId(163), "Deep", sub, "Old/FolderA/Sub/"),
      [HOME, okTwin.id, sub],
    );
    const calls: string[] = [];
    let finishOk: ((response: Response) => void) | undefined;
    const { el } = open({
      [TRASH]: page(nested, failedTwin, okTwin),
      [restoreKey(failedTwin.id)]: () => {
        calls.push("failed");
        return problem(403, "urn:stube:problem:forbidden", "Forbidden");
      },
      [restoreKey(okTwin.id)]: () => {
        calls.push("ok");
        return new Promise<Response>((resolve) => {
          finishOk = resolve;
        });
      },
      [restoreKey(nested.id)]: () => {
        calls.push("nested");
        return restored(nested, nested.name, sub);
      },
    });
    await waitFor(() => row(el, "Deep"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(calls).toEqual(["failed", "ok"]);
      expect(finishOk).toBeDefined();
    });
    finishOk?.(restored(okTwin));
    await waitFor(() => {
      expect(calls).toEqual(["failed", "ok", "nested"]);
      expect(el.querySelector(`[data-entry="${nested.id}"]`)).toBeNull();
      expect(el.querySelector(`[data-entry="${failedTwin.id}"]`)).toBeTruthy();
    });
  });

  it("skips_child_folder_when_reversed_ancestor_fails", async () => {
    const parent = itemAt(folderId(164), "Parent", HOME, "Old/");
    const child = itemAt(folderId(165), "Child", parent.id, "Old/Parent/");
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(child, parent),
      [restoreKey(parent.id)]: () => {
        calls.push("parent");
        return problem(403, "urn:stube:problem:forbidden", "Forbidden");
      },
      [restoreKey(child.id)]: () => {
        calls.push("child");
        return restored(child, child.name, parent.id);
      },
    });
    await waitFor(() => row(el, "Child"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "Parent could not be restored: you don't have permission to restore it. Child was not restored because its parent folder could not be restored.",
      );
    });
    expect(calls).toEqual(["parent"]);
    expect(selected(el, "Child")).toBe("true");
    expect(selected(el, "Parent")).toBe("true");
  });

  it("skips_indirect_folder_with_unselected_intermediate_when_reversed_ancestor_is_gone", async () => {
    const parent = withAncestors(
      itemAt(folderId(170), "Parent", HOME, "Old/"),
      [HOME],
    );
    const sub = folderId(171);
    const child = withAncestors(
      itemAt(folderId(172), "Deep", sub, "Old/Parent/Sub/"),
      [HOME, parent.id, sub],
    );
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(child, parent),
      [restoreKey(parent.id)]: () => {
        calls.push("parent");
        return problem(404, "urn:stube:problem:not-found", "Not found");
      },
      [restoreKey(child.id)]: () => {
        calls.push("child");
        return restored(child);
      },
    });
    await waitFor(() => row(el, "Deep"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "Parent is not in the trash any more. Deep was not restored because its parent folder could not be restored.",
      );
    });
    expect(calls).toEqual(["parent"]);
  });

  it("uses_only_ancestor_ids_for_hidden_subset_and_empty_list", async () => {
    const outer = withAncestors(itemAt(folderId(173), "Outer", HOME, "…/"), [
      HOME,
    ]);
    const empty = withAncestors(
      itemAt(fileId(174), "empty.txt", null, "…/Outer/"),
      [],
    );
    const subset = withAncestors(
      itemAt(fileId(175), "subset.txt", folderId(176), "…/Outer/Inner/"),
      [HOME, folderId(176)],
    );
    const calls: string[] = [];
    const { el } = open({
      [TRASH]: page(outer, empty, subset),
      [restoreKey(outer.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(empty.id)]: () => {
        calls.push("empty");
        return restored(empty);
      },
      [restoreKey(subset.id)]: () => {
        calls.push("subset");
        return restored(subset);
      },
    });
    await waitFor(() => row(el, "empty.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(calls.sort()).toEqual(["empty", "subset"]);
    });
    expect(el.querySelector(`[data-entry="${empty.id}"]`)).toBeNull();
    expect(el.querySelector(`[data-entry="${subset.id}"]`)).toBeNull();
  });

  it("keeps_path_guard_for_legacy_child_without_parent_id_when_parent_fails", async () => {
    const parent = itemAt(folderId(166), "FolderA", HOME, "Old/");
    const child = itemAt(fileId(167), "unknown.txt", null, "Old/FolderA/");
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(parent, child),
      [restoreKey(parent.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(child.id)]: () => {
        calls.push("child");
        return restored(child);
      },
    });
    await waitFor(() => row(el, "unknown.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "FolderA could not be restored: you don't have permission to restore it. unknown.txt was not restored because its parent folder could not be restored.",
      );
    });
    expect(calls).toEqual([]);
  });

  it("orders_equal_visible_depth_folders_stably", async () => {
    const first = itemAt(folderId(168), "First", HOME, "…/Old/");
    const second = itemAt(folderId(169), "Second", HOME, "Old/");
    const calls: string[] = [];
    const { el } = open({
      [TRASH]: page(first, second),
      [restoreKey(first.id)]: () => {
        calls.push("first");
        return restored(first);
      },
      [restoreKey(second.id)]: () => {
        calls.push("second");
        return restored(second);
      },
    });
    await waitFor(() => row(el, "First"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(el.querySelector("[data-entry]")).toBeNull();
    });
    expect(calls).toEqual(["first", "second"]);
  });

  it("explains_mixed_and_all_denied_selections_without_dropping_rows", async () => {
    const allowed = item(fileId(120), "allowed.txt");
    const deniedA = item(fileId(121), "denied-a.txt");
    const deniedB = item(fileId(122), "denied-b.txt");
    const { el } = open({
      [TRASH]: page(allowed, deniedA, deniedB),
      "POST /api/v1/authz/check": async (request: Request) => {
        const body = (await request.json()) as { object: string };
        return Response.json({ allowed: body.object === allowed.id });
      },
    });
    await waitFor(() => row(el, "allowed.txt"));
    pick(el, ["allowed.txt", "denied-a.txt"]);
    await waitFor(() => {
      expect(
        within(el).getByText("Some selected items can’t be restored."),
      ).toBeTruthy();
    });
    expect(within(el).queryByRole("button", { name: "Restore" })).toBeNull();
    expect(selected(el, "allowed.txt")).toBe("true");
    expect(selected(el, "denied-a.txt")).toBe("true");

    pick(el, ["denied-a.txt", "denied-b.txt"]);
    await waitFor(() => {
      expect(
        within(el).getByText("You can’t restore these items."),
      ).toBeTruthy();
    });
    expect(within(el).queryByRole("button", { name: "Restore" })).toBeNull();
    expect(selected(el, "denied-a.txt")).toBe("true");
    expect(selected(el, "denied-b.txt")).toBe("true");
  });

  it("reports_plural_restore_errors", async () => {
    const a = item(fileId(123), "a.txt");
    const b = item(fileId(124), "b.txt");
    const { el, ctx } = open({
      [TRASH]: page(a, b),
      [restoreKey(a.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(b.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
    });
    await waitFor(() => row(el, "a.txt"));
    pick(el, ["a.txt", "b.txt"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "2 items could not be restored: you don't have permission to restore it.",
      );
    });
    expect(selected(el, "a.txt")).toBe("true");
    expect(selected(el, "b.txt")).toBe("true");
  });

  it("does_not_attribute_one_failure_reason_to_every_item_when_reasons_differ", async () => {
    const a = item(fileId(126), "a.txt");
    const b = item(fileId(127), "b.txt");
    const { el, ctx } = open({
      [TRASH]: page(a, b),
      [restoreKey(a.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(b.id)]: () =>
        problem(403, "urn:stube:problem:files:read-only", "Read-only"),
    });
    await waitFor(() => row(el, "a.txt"));
    pick(el, ["a.txt", "b.txt"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const message = ctx.calls.toast.at(-1)?.message ?? "";
      expect(message).toContain(
        "a.txt could not be restored: you don't have permission to restore it.",
      );
      expect(message).toContain(
        "b.txt could not be restored: the destination folder is read-only.",
      );
      expect(message).not.toContain("2 items could not be restored:");
    });
    expect(selected(el, "a.txt")).toBe("true");
    expect(selected(el, "b.txt")).toBe("true");
  });

  it("groups_failures_by_reason_in_first_seen_order", async () => {
    const a = item(fileId(140), "a.txt");
    const b = item(fileId(141), "b.txt");
    const budget = item(fileId(142), "Budget.txt");
    const c = item(fileId(143), "c.txt");
    const answers: Record<string, (response: Response) => void> = {};
    const later = (entry: typeof a) => () =>
      new Promise<Response>((resolve) => {
        answers[entry.id] = resolve;
      });
    const { el, ctx } = open({
      [TRASH]: page(a, b, budget, c),
      [restoreKey(a.id)]: later(a),
      [restoreKey(b.id)]: later(b),
      [restoreKey(budget.id)]: later(budget),
      [restoreKey(c.id)]: later(c),
    });
    await waitFor(() => row(el, "a.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(Object.keys(answers)).toHaveLength(4);
    });
    const readOnly = () =>
      problem(403, "urn:stube:problem:files:read-only", "Read-only");
    answers[a.id]?.(readOnly());
    answers[budget.id]?.(
      problem(403, "urn:stube:problem:forbidden", "Forbidden"),
    );
    answers[c.id]?.(readOnly());
    answers[b.id]?.(readOnly());
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe(
        "3 items could not be restored: the destination folder is read-only. Budget.txt could not be restored: you don't have permission to restore it.",
      );
    });
  });

  it("keeps_permission_errors_retried_by_eachInParallel", async () => {
    const entry = item(fileId(125), "paused.txt");
    let tries = 0;
    const { el } = open({
      [TRASH]: page(entry),
      "POST /api/v1/authz/check": () => {
        tries += 1;
        return tries === 1
          ? problem(429, "urn:stube:problem:rate-limited", "Slow down")
          : Response.json({ allowed: true });
      },
    });
    await waitFor(() => row(el, "paused.txt"));
    pick(el, ["paused.txt"]);
    await waitFor(
      () => {
        expect(
          within(el).getByRole("button", { name: "Restore" }),
        ).toBeTruthy();
      },
      { timeout: 5000 },
    );
    expect(tries).toBeGreaterThan(1);
  });

  it("omits_a_prioritized_item_when_the_remaining_slot_is_too_small", async () => {
    const listed = item(fileId(240), `first-${"a".repeat(448)}`, null);
    const squeezed = item(fileId(241), `second-${"b".repeat(100)}`, null);
    const { el, ctx } = open({
      [TRASH]: page(listed, squeezed),
      [restoreKey(listed.id)]: () => restored(listed),
      [restoreKey(squeezed.id)]: () => restored(squeezed),
    });
    await waitFor(() => row(el, "first-"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const message = ctx.calls.toast.at(-1)?.message ?? "";
      expect(message.length).toBeLessThanOrEqual(500);
      expect(message).toContain(`${listed.name} restored.`);
      expect(message).not.toContain("… restored.");
      expect(message).not.toContain("second-");
      expect(message).toContain("1 more result omitted.");
    });
  });

  it("bounds_a_long_mixed_restore_message_with_priority_and_omitted_count", async () => {
    const renamed = item(fileId(200), "old.txt");
    const fallback = item(fileId(201), `main-${"c".repeat(70)}`);
    const unknown = item(fileId(202), `unknown-${"d".repeat(70)}`, null);
    const longRenamed = Array.from({ length: 3 }, (_, i) =>
      item(fileId(203 + i), `rename-${"e".repeat(260)}-${String(i)}`),
    );
    const ordinary = Array.from({ length: 5 }, (_, i) =>
      item(fileId(210 + i), `ordinary-${"g".repeat(60)}-${String(i)}`),
    );
    const all = [renamed, fallback, unknown, ...longRenamed, ...ordinary];
    const handlers: Record<string, () => Response> = {
      [restoreKey(renamed.id)]: () => restored(renamed, "old (1).txt", OLD),
      [restoreKey(fallback.id)]: () => restored(fallback, fallback.name, HOME),
      [restoreKey(unknown.id)]: () => restored(unknown),
    };
    for (const [i, entry] of longRenamed.entries())
      handlers[restoreKey(entry.id)] = () =>
        restored(entry, `new-${"f".repeat(260)}-${String(i)}`, OLD);
    for (const entry of ordinary)
      handlers[restoreKey(entry.id)] = () => restored(entry);
    const { el, ctx } = open({ [TRASH]: page(...all), ...handlers });
    await waitFor(() => row(el, "old.txt"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const message = ctx.calls.toast.at(-1)?.message ?? "";
      expect(message.length).toBeLessThanOrEqual(500);
      expect(message).toContain(
        "old.txt restored as old (1).txt in its previous folder.",
      );
      expect(message).toContain(
        `${fallback.name} restored to the main folder instead of its previous folder.`,
      );
      expect(message).toContain(`${unknown.name} restored.`);
      expect(message).toContain("5 items restored to their previous folders.");
      expect(message).toContain("2 more results omitted.");
      expect(message).toContain("…");
      expect(message).not.toContain("ordinary-");
    });
  });

  it("bounds_a_single_long_unicode_rename_and_keeps_its_destination", async () => {
    const entry = item(fileId(220), "😀".repeat(180));
    const { el, ctx } = open({
      [TRASH]: page(entry),
      [restoreKey(entry.id)]: () => restored(entry, "🚀".repeat(180), HOME),
    });
    await waitFor(() => row(el, "😀"));
    pick(el, ["😀"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const message = ctx.calls.toast.at(-1)?.message ?? "";
      expect(message.length).toBeLessThanOrEqual(500);
      expect(message).toContain("…");
      expect(message).toContain(" restored as ");
      expect(
        message.endsWith(" in the main folder instead of its previous folder."),
      ).toBe(true);
      const lone =
        /(^|[^\uD800-\uDBFF])[\uDC00-\uDFFF]|[\uD800-\uDBFF](?![\uDC00-\uDFFF])/;
      expect(lone.test(message)).toBe(false);
    });
  });

  it("bounds_combined_restore_errors_and_keeps_selection_to_retry", async () => {
    const parent = itemAt(folderId(230), "FolderA", HOME, "Old/");
    const skipped = itemAt(
      fileId(231),
      "skipped.txt",
      parent.id,
      "Old/FolderA/",
    );
    const gone = item(fileId(232), "gone.txt");
    const failed = Array.from({ length: 8 }, (_, i) =>
      item(fileId(233 + i), `fail-${String(i)}.txt`),
    );
    const handlers: Record<string, () => Response> = {
      [restoreKey(parent.id)]: () =>
        problem(403, "urn:stube:problem:forbidden", "Forbidden"),
      [restoreKey(gone.id)]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found"),
    };
    for (const [i, entry] of failed.entries())
      handlers[restoreKey(entry.id)] = () =>
        problem(422, "urn:stube:problem:validation", "Validation", {
          detail: `reason ${String(i)} ${"x".repeat(70)}`,
        });
    const { el, ctx } = open({
      [TRASH]: page(parent, skipped, gone, ...failed),
      ...handlers,
    });
    await waitFor(() => row(el, "FolderA"));
    const list = el.querySelector<HTMLElement>("[role=listbox]");
    if (!list) throw new Error("no list");
    fireEvent.keyDown(list, { key: "a", ctrlKey: true });
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      const toast = ctx.calls.toast.at(-1);
      const message = toast?.message ?? "";
      expect(toast?.opts?.kind).toBe("error");
      expect(message.length).toBeLessThanOrEqual(500);
      expect(message).toContain("not in the trash any more");
      expect(message).toContain("parent folder could not be restored");
      expect(message).toContain("could not be restored");
      expect(message).toContain("omitted");
      expect(selected(el, "fail-0.txt")).toBe("true");
      expect(within(el).getByRole("button", { name: "Restore" })).toBeTruthy();
    });
  });

  it("skips_an_indirect_descendant_after_a_truncated_parent_path_failure", async () => {
    const parent = itemAt(folderId(130), "Truncated", HOME, "…/");
    const child = itemAt(
      fileId(131),
      "hidden.txt",
      folderId(132),
      "…/Truncated/B/",
    );
    const calls: string[] = [];
    const { el, ctx } = open({
      [TRASH]: page(parent, child),
      [restoreKey(parent.id)]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found"),
      [restoreKey(child.id)]: () => {
        calls.push("child");
        return restored(child);
      },
    });
    await waitFor(() => row(el, "Truncated"));
    pick(el, ["hidden.txt", "Truncated"]);
    await ready(el);
    fireEvent.click(restoreButton(el));
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toContain(
        "hidden.txt was not restored because its parent folder could not be restored.",
      );
    });
    expect(calls).toEqual([]);
    expect(selected(el, "hidden.txt")).toBe("true");
  });
});
