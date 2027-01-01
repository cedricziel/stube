import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { album, pageOf } from "./albums-helpers.ts";
import {
  backToList,
  closeViewer,
  countOf,
  held,
  openFirstAlbum,
  server,
  settle,
  startRemoval,
  tileOf,
} from "./album-count-helpers.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

const UPDATING = "Updating count…";
const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");

/** A request the test lets through, or fails as a network error, when it says so. */
function hold() {
  let open: () => void = () => undefined;
  let fail: () => void = () => undefined;
  const promise = new Promise<void>((resolve, reject) => {
    open = resolve;
    fail = () => {
      reject(new TypeError("offline"));
    };
  });
  return {
    promise,
    open: () => {
      open();
    },
    fail: () => {
      fail();
    },
  };
}

/** Every text the count of album 1 shows from now on. */
function watchCount(n: number): { stop: () => string[] } {
  const seen: string[] = [];
  const read = () => {
    const text = countOf(n);
    if (seen.at(-1) !== text) seen.push(text);
  };
  read();
  const observer = new MutationObserver(read);
  observer.observe(tileOf(n), {
    subtree: true,
    childList: true,
    characterData: true,
  });
  return {
    stop: () => {
      observer.disconnect();
      return seen;
    },
  };
}

describe("A removal still out when the member is back on the list", () => {
  it("the_list_says_updating_and_when_it_settles_one_silent_read_shows_the_servers_count", async () => {
    const answer = hold();
    const s = server({
      count: 5,
      countAfter: () => 9,
      after: (n) => (n === 1 ? answer.promise : undefined),
    });
    await openFirstAlbum();
    await startRemoval(2, 2);
    await waitFor(() => {
      expect(s.removes).toHaveLength(1);
    });
    await closeViewer();
    await backToList();
    await settle();

    expect(countOf(1)).toBe(UPDATING);
    // Leaving the album did not take the request back: it runs on the section's signal.
    expect(s.signals[0]?.aborted).toBe(false);
    expect(s.lists).toHaveLength(1);
    const focused = document.activeElement;
    const page = recordStatus(pageStatus());

    answer.open();
    await waitFor(() => {
      expect(countOf(1)).toBe("9 items");
    });

    expect(s.lists).toHaveLength(2);
    expect(document.activeElement).toBe(focused);
    expect(said(page)).toEqual([]);
  });

  it("a_read_sent_before_the_second_removal_settled_does_not_clear_it_and_the_next_one_does", async () => {
    const first = hold();
    const second = hold();
    const read = held();
    const s = server({
      count: 5,
      after: (n) =>
        n === 1 ? first.promise : n === 2 ? second.promise : undefined,
      list: (n) => (n === 2 ? read.promise : undefined),
    });
    await openFirstAlbum();
    await startRemoval(2, 2);
    await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    await screen.findByRole("dialog", { name: /^Photo from/ });
    await fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Remove from album",
      }),
    );
    await waitFor(() => {
      expect(s.removes).toHaveLength(2);
    });
    await closeViewer();
    await backToList();
    await settle();
    expect(countOf(1)).toBe(UPDATING);

    // The first removal settles: a read is sent, and waits. The second settles while it is out.
    first.open();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });
    second.open();
    await settle();
    const counts = watchCount(1);
    // The read answers with the count as it was after the first removal alone.
    read.resolve(pageOf([album(1, { count: 4 })]));
    await waitFor(() => {
      expect(countOf(1)).toBe("3 items");
    });

    expect(counts.stop()).not.toContain("4 items");
    expect(s.lists).toHaveLength(3);
  });

  it("a_read_that_answers_while_another_removal_is_still_out_leaves_the_count_unknown", async () => {
    const first = hold();
    const second = hold();
    const read = held();
    const s = server({
      count: 5,
      after: (n) =>
        n === 1 ? first.promise : n === 2 ? second.promise : undefined,
      list: (n) => (n === 2 ? read.promise : undefined),
    });
    await openFirstAlbum();
    await startRemoval(2, 2);
    await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    await screen.findByRole("dialog", { name: /^Photo from/ });
    await fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", {
        name: "Remove from album",
      }),
    );
    await waitFor(() => {
      expect(s.removes).toHaveLength(2);
    });
    await closeViewer();
    await backToList();
    first.open();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });

    // The read answers with the count after the first removal, while the second is still out.
    read.resolve(pageOf([album(1, { count: 4 })]));
    await settle();
    expect(countOf(1)).toBe(UPDATING);
    second.open();

    await waitFor(() => {
      expect(countOf(1)).toBe("3 items");
    });
  });

  it("an_outcome_nobody_knows_still_reads_the_count_and_guesses_nothing", async () => {
    const answer = hold();
    const read = held();
    const s = server({
      count: 5,
      after: (n) => (n === 1 ? answer.promise : undefined),
      list: (n) => (n === 2 ? read.promise : undefined),
    });
    await openFirstAlbum();
    await startRemoval(2, 2);
    await waitFor(() => {
      expect(s.removes).toHaveLength(1);
    });
    await closeViewer();
    await backToList();

    // The request is lost after it was sent: it may or may not have taken the photo out.
    answer.fail();
    await waitFor(() => {
      expect(s.lists).toHaveLength(2);
    });
    expect(countOf(1)).toBe(UPDATING);
    read.resolve(pageOf([album(1, { count: 5 })]));

    await waitFor(() => {
      expect(countOf(1)).toBe("5 items");
    });
  });

  it("leaving_the_section_aborts_the_request_and_nothing_comes_of_a_late_answer", async () => {
    const answer = hold();
    const s = server({
      count: 5,
      after: (n) => (n === 1 ? answer.promise : undefined),
    });
    await openFirstAlbum();
    await startRemoval(2, 2);
    await waitFor(() => {
      expect(s.removes).toHaveLength(1);
    });
    await closeViewer();
    await backToList();

    s.app.ctx.navigate("/");
    await settle();
    expect(s.signals[0]?.aborted).toBe(true);
    answer.open();
    await settle();

    expect(s.lists).toHaveLength(1);
  });
});
