import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { ALBUMS_PATH, albumPath } from "../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  problem,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  A,
  UUID_A,
  album1,
  field,
  heading,
  openEdit,
  save,
  type,
} from "./album-edit-helpers.ts";

beforeAll(polyfillDialog);

const B = album(2).id;
const UUID_B = B.slice(B.lastIndexOf(":") + 1);

interface Held {
  readonly promise: Promise<Response>;
  readonly resolve: (response: Response) => void;
}
const held = (): Held => {
  let resolve: (response: Response) => void = () => undefined;
  const promise = new Promise<Response>((done) => {
    resolve = done;
  });
  return { promise, resolve };
};
const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 5; turn += 1)
    await new Promise((done) => setTimeout(done, 0));
};
const closed = () =>
  waitFor(() => {
    expect(screen.queryByRole("dialog", { name: "Edit album" })).toBeNull();
  });
const tiles = (): string[] =>
  screen
    .getAllByRole("listitem")
    .map((tile) => tile.querySelector(".title")?.textContent ?? "");
/** What a field says about itself: its help text. */
const noteOf = (input: HTMLElement) =>
  (input.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ")
    .trim();
const SAVED = "Saved. Your newer changes aren't saved yet.";

/** Album `n` as an answer carries it, at `revision`, stamped `at`. */
const answer = (
  n: 1 | 2,
  revision: number,
  title: string,
  at = "2026-07-12T11:00:00Z",
): Response =>
  json(detailOf(n, { title, description: "", revision, updated_at: at }));

type Step = Response | Held;
interface Script {
  readonly reads: Step[];
  readonly patches: Step[];
}

/**
 * A server whose answers are scripted per album: each `GET /albums/{id}` takes the next step of
 * `reads`, each PATCH the next of `patches`; a `Held` waits until the test answers it.
 */
function scripted(
  scripts: { 1: Script; 2?: Script },
  lists: (count: number) => Response | Promise<Response> = () =>
    pageOf([album(2), album(1)]),
) {
  const sent: { album: 1 | 2; ifMatch: string | null; raw: string }[] = [];
  const next = (queue: Step[]): Response | Promise<Response> => {
    const [first] = queue.splice(0, 1);
    if (first === undefined) return problem("Unscripted", 500);
    return first instanceof Response ? first : first.promise;
  };
  const which = (url: URL): 1 | 2 | null =>
    url.pathname.endsWith(UUID_A)
      ? 1
      : url.pathname.endsWith(UUID_B)
        ? 2
        : null;
  return {
    sent,
    options: {
      albums: (_url: URL, count: number) => lists(count),
      detail: (url: URL) => {
        const n = which(url);
        return n === null
          ? problem("Not found", 404)
          : next(scripts[n]?.reads ?? []);
      },
      other: (url: URL, init?: RequestInit) => {
        const n = which(url);
        if (init?.method !== "PATCH" || n === null) return undefined;
        sent.push({
          album: n,
          ifMatch: new Headers(init.headers).get("if-match"),
          raw: typeof init.body === "string" ? init.body : "",
        });
        return next(scripts[n]?.patches ?? []);
      },
    },
  };
}

const openFromList = async (name: RegExp, title: string): Promise<void> => {
  await fireEvent.click(await screen.findByRole("button", { name }));
  await heading(title);
};
const editTo = async (title: string): Promise<void> => {
  const dialog = await openEdit();
  await type(dialog, "Title", title);
  await save(dialog);
};
const toList = async (app: ReturnType<typeof open>): Promise<void> => {
  app.ctx.navigate(ALBUMS_PATH);
  await screen.findAllByRole("listitem");
};

describe("Edit album answers that arrive out of order", () => {
  /**
   * The edit that went first answers last: the member leaves the screen with it pending, comes
   * back and saves again, and only then does the first answer. Returns once it has, with album 1 at
   * revision 3 ("C") and, when `between`, album 2 edited after it ("X").
   */
  async function outOfOrder(
    stamps: readonly [string, string],
    between = false,
  ) {
    const first = held();
    const scripts = {
      1: {
        reads: [
          answer(1, 1, "Album 1", stamps[0]),
          answer(1, 2, "B", stamps[0]),
        ] as Step[],
        patches: [first, answer(1, 3, "C", stamps[1])] as Step[],
      },
      2: {
        reads: [answer(2, 1, "Album 2")] as Step[],
        patches: [answer(2, 2, "X")] as Step[],
      },
    };
    const server = scripted(scripts);
    const app = open(ALBUMS_PATH, server.options);
    await openFromList(/Album 1/, "Album 1");
    await editTo("B");
    await toList(app);
    await openFromList(/Album 1/, "B");
    await editTo("C");
    await heading("C");
    await toList(app);
    expect(tiles()).toEqual(["C", "Album 2"]);
    if (between) {
      await openFromList(/Album 2/, "Album 2");
      await editTo("X");
      await heading("X");
      await toList(app);
      expect(tiles()).toEqual(["X", "C"]);
    }
    first.resolve(answer(1, 2, "B", stamps[0]));
    await settle();
    return { app, scripts };
  }

  const ASCENDING = ["2026-07-12T11:00:01Z", "2026-07-12T11:00:02Z"] as const;

  it("a_late_older_save_answer_does_not_put_its_words_back_in_the_list", async () => {
    await outOfOrder(ASCENDING);
    expect(tiles()).toEqual(["C", "Album 2"]);
  });

  it("a_late_older_save_answer_does_not_take_the_top_from_a_newer_edit", async () => {
    await outOfOrder(ASCENDING, true);
    expect(tiles()).toEqual(["X", "C"]);
  });

  it.each([
    [
      "the_same_timestamp",
      "2026-07-12T11:00:00.000300Z",
      "2026-07-12T11:00:00.000300Z",
    ],
    // The older revision began its transaction later, so its stamp is later: time cannot order them.
    [
      "a_later_timestamp_on_the_older_revision",
      "2026-07-12T11:00:00.000900Z",
      "2026-07-12T11:00:00.000100Z",
    ],
  ])(
    "a_late_older_save_answer_loses_to_the_newer_one_with_%s",
    async (_name, older, newer) => {
      await outOfOrder([older, newer], true);
      expect(tiles()).toEqual(["X", "C"]);
    },
  );

  it("a_later_real_edit_after_the_out_of_order_pair_updates_the_words_and_takes_the_top", async () => {
    const { app, scripts } = await outOfOrder(ASCENDING, true);
    expect(tiles()).toEqual(["X", "C"]);
    scripts[1].reads.push(answer(1, 3, "C"));
    scripts[1].patches.push(answer(1, 4, "D"));

    await openFromList(/^C /, "C");
    await editTo("D");
    await heading("D");
    await toList(app);

    expect(tiles()).toEqual(["D", "X"]);
  });
});

describe("Edit album answers for a screen that has moved on", () => {
  it("a_late_reread_of_an_older_revision_leaves_the_header_the_list_and_the_next_save_alone", async () => {
    const reread = held();
    const scripts = {
      1: {
        reads: [
          answer(1, 1, "Album 1"),
          reread,
          answer(1, 3, "Gamma"),
        ] as Step[],
        patches: [
          problem(
            "Precondition failed",
            412,
            "urn:stube:problem:precondition-failed",
          ),
          answer(1, 4, "Delta"),
        ] as Step[],
      },
      2: { reads: [answer(2, 1, "Album 2")] as Step[], patches: [] as Step[] },
    };
    const server = scripted(scripts);
    const app = open(ALBUMS_PATH, server.options);
    await openFromList(/Album 1/, "Album 1");
    await editTo("B");
    // The save was refused as stale: the dialog reads the album again, and that read is slow.
    await waitFor(() => {
      expect(scripts[1].reads).toHaveLength(1);
    });
    app.ctx.navigate(albumPath(B));
    await heading("Album 2");
    app.ctx.navigate(albumPath(A));
    await heading("Gamma");

    reread.resolve(answer(1, 2, "Beta"));
    await settle();

    expect(await heading("Gamma")).not.toBeNull();
    expect(
      screen.queryByRole("heading", { level: 1, name: "Beta" }),
    ).toBeNull();
    const dialog = await openEdit();
    expect(field(dialog, "Title").value).toBe("Gamma");
    await type(dialog, "Title", "Delta");
    await save(dialog);
    await closed();
    expect(server.sent[1]?.ifMatch).toBe('"3"');
    await toList(app);
    // The list was read before either edit; the stale answer did not change it.
    expect(tiles()).toEqual(["Delta", "Album 2"]);
  });

  it("a_late_older_save_answer_does_not_put_its_words_over_a_newer_header", async () => {
    const reread = held();
    const own = held();
    const scripts = {
      1: {
        reads: [answer(1, 1, "Album 1"), reread, answer(1, 2, "Two")] as Step[],
        patches: [
          problem(
            "Precondition failed",
            412,
            "urn:stube:problem:precondition-failed",
          ),
          own,
          answer(1, 5, "Next"),
        ] as Step[],
      },
      2: { reads: [answer(2, 1, "Album 2")] as Step[], patches: [] as Step[] },
    };
    const server = scripted(scripts);
    const app = open(ALBUMS_PATH, server.options);
    await openFromList(/Album 1/, "Album 1");
    await editTo("B");
    await waitFor(() => {
      expect(scripts[1].reads).toHaveLength(1);
    });
    app.ctx.navigate(albumPath(B));
    await heading("Album 2");
    app.ctx.navigate(albumPath(A));
    await heading("Two");
    // The member's edit commits first, then someone else's; the slow read shows the latter first.
    await editTo("Mine");
    await waitFor(() => {
      expect(server.sent).toHaveLength(2);
    });
    reread.resolve(answer(1, 4, "Theirs"));
    await heading("Theirs");
    own.resolve(answer(1, 3, "Mine"));
    await settle();

    expect(await heading("Theirs")).not.toBeNull();
    await closed();
    await editTo("Next");
    await closed();
    expect(server.sent[2]?.ifMatch).toBe('"4"');
  });

  /**
   * The list read is still on its way when the member edits; the edit's answer is older than what
   * the list read shows, and must not put its words over them.
   */
  async function readingWhileEditing(resolveEdit: boolean) {
    const reload = held();
    const edit = held();
    const scripts = {
      1: {
        reads: [answer(1, 1, "Album 1")] as Step[],
        patches: [resolveEdit ? edit : answer(1, 5, "R5")] as Step[],
      },
    };
    const server = scripted(scripts, (count) =>
      count === 1
        ? problem("Boom", 500)
        : count === 2
          ? reload.promise
          : pageOf([album(2), album(1)]),
    );
    const app = open(ALBUMS_PATH, server.options);
    await fireEvent.click(
      await screen.findByRole("button", { name: /retry|try again/i }),
    );
    app.ctx.navigate(albumPath(A));
    await heading("Album 1");
    return { app, server, reload, edit };
  }

  it("an_edit_sent_before_the_list_read_answered_does_not_put_older_words_over_it", async () => {
    const { app, reload, edit } = await readingWhileEditing(true);
    await editTo("R3");
    reload.resolve(pageOf([album(2), album(1, { title: "R4" })]));
    await settle();
    edit.resolve(answer(1, 3, "R3"));
    await settle();

    await toList(app);
    expect(tiles()).toEqual(["Album 2", "R4"]);
  });

  it("an_edit_sent_after_the_list_read_answered_updates_the_words_and_takes_the_top", async () => {
    const { app, reload } = await readingWhileEditing(false);
    reload.resolve(pageOf([album(2), album(1, { title: "R4" })]));
    await settle();
    await editTo("R5");
    await heading("R5");

    await toList(app);
    expect(tiles()).toEqual(["R5", "Album 2"]);
  });
});

describe("Edit album typed into while the save is pending", () => {
  const stamp = "2026-07-12T11:00:00Z";
  async function pending(
    submitted: readonly [string, string],
    typed: readonly [string, string],
  ) {
    const first = held();
    const server = album1((count) => (count === 1 ? first.promise : undefined));
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, submitted[0], submitted[1]);
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    await type(dialog, typed[0], typed[1]);
    Object.assign(server.state, {
      [submitted[0].toLowerCase()]: submitted[1].trim(),
      revision: 2,
    });
    first.resolve(json(detailOf(1, { ...server.state, updated_at: stamp })));
    return { server, dialog };
  }
  const notice = (dialog: HTMLElement) =>
    within(dialog).getByRole("status").textContent;

  it("words_typed_into_the_same_field_keep_the_dialog_open_and_go_out_on_the_next_save", async () => {
    const { server, dialog } = await pending(["Title", "B"], ["Title", "C"]);
    await waitFor(() => {
      expect(notice(dialog)).toBe(SAVED);
    });
    expect(field(dialog, "Title").value).toBe("C");
    expect(await heading("B")).not.toBeNull();

    await save(dialog);
    await closed();

    expect(server.patches[1]?.raw).toBe('{"title":"C"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    expect(server.state).toMatchObject({ title: "C", revision: 3 });
  });

  it("a_description_typed_after_a_title_was_submitted_is_kept_and_sent_alone", async () => {
    const { server, dialog } = await pending(
      ["Title", "B"],
      ["Description", "At dusk"],
    );
    await waitFor(() => {
      expect(notice(dialog)).toBe(SAVED);
    });
    expect(field(dialog, "Description").value).toBe("At dusk");

    await save(dialog);
    await closed();

    expect(server.patches[1]?.raw).toBe('{"description":"At dusk"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    expect(server.state).toMatchObject({
      title: "B",
      description: "At dusk",
      revision: 3,
    });
  });

  it("a_title_typed_after_a_description_was_submitted_is_kept_and_sent_alone", async () => {
    const { server, dialog } = await pending(
      ["Description", "On the beach"],
      ["Title", "Mine"],
    );
    await waitFor(() => {
      expect(notice(dialog)).toBe(SAVED);
    });
    expect(field(dialog, "Title").value).toBe("Mine");

    await save(dialog);
    await closed();

    expect(server.patches[1]?.raw).toBe('{"title":"Mine"}');
    expect(server.patches[1]?.ifMatch).toBe('"2"');
    expect(server.patches[1]?.key).not.toBe(server.patches[0]?.key);
    expect(server.state).toMatchObject({
      title: "Mine",
      description: "On the beach",
      revision: 3,
    });
  });

  it("nothing_typed_while_pending_closes_the_dialog_on_success", async () => {
    const first = held();
    const server = album1((count) => (count === 1 ? first.promise : undefined));
    open(albumPath(A), server.options);
    await heading("Album 1");
    const dialog = await openEdit();
    await type(dialog, "Title", "B");
    await save(dialog);
    await waitFor(() => {
      expect(server.patches).toHaveLength(1);
    });
    first.resolve(
      json(detailOf(1, { title: "B", description: "By the sea", revision: 2 })),
    );

    await closed();
    expect(await heading("B")).not.toBeNull();
    expect(server.patches).toHaveLength(1);
  });

  it("a_space_typed_after_the_title_is_not_a_newer_change", async () => {
    await pending(["Title", "B"], ["Title", "B "]);

    await closed();
    expect(within(document.body).queryByText(SAVED)).toBeNull();
  });

  it("a_refusal_after_a_kept_dialog_rebases_from_what_was_saved_and_keeps_the_newer_words", async () => {
    const { server, dialog } = await pending(
      ["Title", "B"],
      ["Description", "D"],
    );
    await waitFor(() => {
      expect(notice(dialog)).toBe(SAVED);
    });
    // Someone else renames the album meanwhile.
    Object.assign(server.state, { title: "Theirs", revision: 3 });

    await save(dialog);
    await waitFor(() => {
      expect(field(dialog, "Title").value).toBe("Theirs");
    });
    expect(field(dialog, "Description").value).toBe("D");
    expect(noteOf(field(dialog, "Title"))).toBe("");
    await save(dialog);
    await closed();

    expect(server.patches[2]?.raw).toBe('{"description":"D"}');
    expect(server.patches[2]?.ifMatch).toBe('"3"');
    expect(server.state).toMatchObject({
      title: "Theirs",
      description: "D",
      revision: 4,
    });
  });
});
