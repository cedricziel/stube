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
});
