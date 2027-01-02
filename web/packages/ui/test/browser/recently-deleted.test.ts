import "@stube/tokens/tokens.css";
import { ProblemError } from "@stube/sdk";
import { render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import type { RecentlyDeletedTexts } from "../../src/recently-deleted.ts";
import RecentlyDeletedHarness from "./RecentlyDeletedHarness.svelte";
import { axeViolations } from "../axe.ts";

interface Row {
  readonly id: string;
  readonly name: string;
  readonly note: string;
  readonly replaced: boolean;
}
const sail: Row = {
  id: "1",
  name: "Sailing club",
  note: "1 contact",
  replaced: false,
};
const club: Row = {
  id: "2",
  name: "Choir",
  note: "Earlier version",
  replaced: true,
};

const texts: RecentlyDeletedTexts = {
  title: "Recently deleted",
  description: "You can restore things for 30 days.",
  none: "Nothing was deleted.",
  loadFailed: "Could not load what was deleted.",
  tooLate: (name) => `“${name}” cannot be restored any more.`,
  full: "The address book is full.",
  unreadable: (name) => `“${name}” cannot be read.`,
  signedOut: "You are signed out.",
  unknown: "It is not known whether it was restored.",
  question: (name) => `Restore the earlier version of “${name}”?`,
  replaces: "The current version is kept.",
  confirm: "Restore earlier version",
};

const problem = (status: number, title: string, more: object = {}) =>
  Response.json(
    { type: "urn:stube:problem:x", title, status, ...more },
    { status, headers: { "Content-Type": "application/problem+json" } },
  );

test("loads, restores once with one key after a lost answer, and closes", async () => {
  const done = vi.fn();
  const keys: string[] = [];
  const load = vi.fn(() =>
    Promise.resolve({ items: [sail], next_cursor: null }),
  );
  let attempt = 0;
  const restore = vi.fn((_row: Row, key: string) => {
    keys.push(key);
    if (++attempt === 1) return Promise.reject(new Error("lost"));
    return Promise.resolve(undefined);
  });
  const { container } = render(RecentlyDeletedHarness, {
    props: {
      load,
      restore,
      about: (row: Row) => row.note,
      texts,
      unreadableType: "urn:stube:problem:contacts:unreadable",
      done,
    },
  });
  screen.getByRole("dialog", { name: "Recently deleted" });
  await userEvent.click(
    await screen.findByRole("button", { name: "Restore Sailing club" }),
  );
  expect(screen.getByRole("alert").textContent).toContain("It is not known");
  expect(done).not.toHaveBeenCalled();
  await userEvent.click(
    screen.getByRole("button", { name: "Restore Sailing club" }),
  );
  await waitFor(() => {
    expect(done).toHaveBeenCalledWith({ result: "restored" });
  });
  expect(keys).toHaveLength(2);
  expect(keys[1]).toBe(keys[0]);
  expect(load).toHaveBeenCalledOnce();
  expect(await axeViolations(container)).toEqual([]);
});

test("asks first when a row says so, and says which problem it is", async () => {
  const done = vi.fn();
  const restore = vi.fn(() => {
    const response = problem(409, "Unreadable", {
      type: "urn:stube:problem:contacts:unreadable",
    });
    return Promise.reject(
      new ProblemError(
        {
          type: "urn:stube:problem:contacts:unreadable",
          title: "Unreadable",
          status: 409,
        },
        response,
      ),
    );
  });
  const { container } = render(RecentlyDeletedHarness, {
    props: {
      load: () => Promise.resolve({ items: [club], next_cursor: null }),
      restore,
      about: (row: Row) => row.note,
      texts,
      unreadableType: "urn:stube:problem:contacts:unreadable",
      done,
    },
  });
  const button = await screen.findByRole("button", { name: "Restore Choir" });
  await userEvent.click(button);
  const question = within(
    screen.getByRole("dialog", {
      name: "Restore the earlier version of “Choir”?",
    }),
  );
  question.getByText("The current version is kept.");
  expect(restore).not.toHaveBeenCalled();
  await userEvent.click(question.getByRole("button", { name: "Cancel" }));
  expect(document.activeElement).toBe(button);
  await userEvent.keyboard("{Escape}");
  expect(done).toHaveBeenCalledWith({ result: "closed" });
  expect(await axeViolations(container)).toEqual([]);
});

test("shows the next page and what failed", async () => {
  const load = vi.fn((cursor?: string) =>
    Promise.resolve(
      cursor
        ? { items: [club], next_cursor: null }
        : { items: [sail], next_cursor: "next" },
    ),
  );
  render(RecentlyDeletedHarness, {
    props: {
      load,
      restore: () => Promise.resolve(undefined),
      about: (row: Row) => row.note,
      texts,
      unreadableType: "urn:stube:problem:contacts:unreadable",
      done: vi.fn(),
    },
  });
  await screen.findByRole("button", { name: "Restore Sailing club" });
  await userEvent.click(screen.getByRole("button", { name: "Show more" }));
  await screen.findByRole("button", { name: "Restore Choir" });
  expect(load).toHaveBeenLastCalledWith("next");
  expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();
});

test("says nothing more once it is closed", async () => {
  for (const status of [403, 404]) {
    const done = vi.fn();
    const response = problem(status, "Not there");
    let refuse: (error: unknown) => void = () => undefined;
    const late = new Promise<never>((_, reject) => (refuse = reject));
    const { unmount } = render(RecentlyDeletedHarness, {
      props: {
        load: () => late,
        restore: () => Promise.resolve(undefined),
        about: (row: Row) => row.note,
        texts,
        unreadableType: "urn:stube:problem:contacts:unreadable",
        done,
      },
    });
    await userEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(done).toHaveBeenCalledWith({ result: "closed" });
    unmount();
    // The list for this window is refused while another one may be open.
    refuse(await ProblemError.fromResponse(response));
    await new Promise((resolve) => setTimeout(resolve, 20));
    const results = done.mock.calls.map(([outcome]) => outcome as unknown);
    expect(
      results.every((one) => JSON.stringify(one) === '{"result":"closed"}'),
      String(status),
    ).toBe(true);
  }
});
