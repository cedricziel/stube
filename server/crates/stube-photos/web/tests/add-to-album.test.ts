import { beforeAll, describe, expect, it, vi } from "vitest";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import { ProblemError, type ApiAccess } from "@stube/sdk";
import AddToAlbum from "../src/AddToAlbum.svelte";
import {
  ADD_LIMIT,
  addBlock,
  addOutcome,
  createAddKeyHolder,
} from "../src/albums.ts";
import { SELECTION_CAP } from "../src/selection.ts";
import { album, asset, json, pageOf, problem } from "./albums-helpers.ts";
import { made } from "./album-picker-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const IDS = [asset(3), asset(1), asset(2)];
const added = () => json({ added: IDS, skipped: [] });
const albumId = (n: number) => album(n).id.split(":").pop() ?? "";

interface Sent {
  readonly key: string | null;
  readonly body: string;
  readonly path: string;
}

/** An api over the album list, `POST /albums` and `POST /albums/{id}/assets`; every request is kept. */
function server(
  adds: (sent: Sent, count: number) => Response | Promise<Response>,
) {
  const sent: Sent[] = [];
  const requests: string[] = [];
  const creates: string[] = [];
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (target, init) => {
      const url = new URL(target, "http://stube.test");
      requests.push(`${init?.method ?? "GET"} ${url.pathname}${url.search}`);
      if (url.pathname.endsWith("/assets") && init?.method === "POST") {
        const one = {
          key: new Headers(init.headers).get("idempotency-key"),
          body: typeof init.body === "string" ? init.body : "",
          path: url.pathname,
        };
        sent.push(one);
        return Promise.resolve(adds(one, sent.length));
      }
      if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
        creates.push(typeof init.body === "string" ? init.body : "");
        return Promise.resolve(made(9, "Holiday"));
      }
      return Promise.resolve(pageOf([album(1), album(2)]));
    },
  };
  return { api, sent, requests, creates };
}

function mountAdd(api: ApiAccess, ids: readonly string[] = IDS) {
  const ondone = vi.fn<(message: string) => void>();
  const view = render(AddToAlbum, {
    open: true,
    api,
    signal: new AbortController().signal,
    ids,
    ondone,
  });
  return { ondone, view };
}
const picker = () => screen.getByRole("dialog", { name: "Add to album" });
const press = async (name: RegExp | string) => {
  await fireEvent.click(within(picker()).getByRole("button", { name }));
};
const choose = async (name: RegExp) => {
  await fireEvent.click(await screen.findByRole("radio", { name }));
};
describe("Adding to an album", () => {
  it("add_posts_the_sorted_ids_with_a_quoted_key_and_reports_the_summary_once_closed", async () => {
    const { api, sent } = server(added);
    const { ondone } = mountAdd(api);
    await choose(/Album 2/);

    await press("Add");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledTimes(1);
    });
    expect(ondone).toHaveBeenCalledWith("Added 3 photos.", []);
    expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    expect(sent).toHaveLength(1);
    expect(sent[0]?.path).toBe(`/api/photos/v1/albums/${albumId(2)}/assets`);
    expect(sent[0]?.body).toBe(
      JSON.stringify({ assets: [asset(1), asset(2), asset(3)] }),
    );
    expect(sent[0]?.key).toMatch(/^"[^"]+"$/);
  });

  it.each([
    ["no_answer", () => Promise.reject(new TypeError("offline"))],
    ["a_5xx", () => problem("Down", 503)],
    ["a_429", () => problem("Slow down", 429)],
    [
      "a_request_still_running",
      () => problem("In flight", 409, "urn:stube:problem:conflict"),
    ],
  ])(
    "a_retry_after_%s_sends_the_same_key_and_the_same_bytes",
    async (_name, first) => {
      const { api, sent } = server((_, count) =>
        count === 1 ? first() : added(),
      );
      mountAdd(api);
      await choose(/Album 1/);
      await press("Add");
      expect(
        await within(picker()).findByText("The photos couldn't be added"),
      ).not.toBeNull();

      await press("Retry");

      await waitFor(() => {
        expect(sent).toHaveLength(2);
      });
      expect(sent[1]?.key).toBe(sent[0]?.key);
      expect(sent[1]?.body).toBe(sent[0]?.body);
      expect(sent[0]?.key).toMatch(/^"[^"]+"$/);
    },
  );

  it.each([
    [
      "a_400",
      "Too many photos",
      () => problem("Too many photos", 400, "urn:stube:problem:validation"),
    ],
    ["a_422", "Not these", () => problem("Not these", 422)],
  ])("after_%s_the_next_add_renews_the_key", async (_name, title, first) => {
    const { api, sent } = server((_, count) =>
      count === 1 ? first() : added(),
    );
    mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    expect(await within(picker()).findByText(title)).not.toBeNull();
    expect(
      within(picker()).queryByRole("button", { name: "Retry" }),
    ).toBeNull();

    await press("Add");

    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
  });

  it("after_an_add_that_worked_the_next_opening_has_a_new_key", async () => {
    const { api, sent } = server(added);
    const { ondone, view } = mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    await waitFor(() => {
      expect(ondone).toHaveBeenCalledTimes(1);
    });

    await view.rerender({ open: true });
    await choose(/Album 1/);
    await press("Add");

    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
  });

  it("a_picker_closed_and_opened_again_is_a_new_request_with_a_new_key", async () => {
    const { api, sent } = server((_, count) =>
      count === 1 ? problem("Down", 503) : added(),
    );
    const view = render(AddToAlbum, {
      open: true,
      api,
      signal: new AbortController().signal,
      ids: IDS,
      ondone: vi.fn(),
    });
    await choose(/Album 1/);
    await press("Add");
    await within(picker()).findByRole("button", { name: "Retry" });
    await press("Cancel");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });

    await view.rerender({ open: true });
    await choose(/Album 1/);
    await press("Add");

    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
  });

  it("a_missing_or_forbidden_album_says_it_is_gone_and_reads_the_albums_again", async () => {
    const { api, requests } = server(() =>
      problem("Not found", 404, "urn:stube:problem:not-found"),
    );
    mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    expect(
      await within(picker()).findByText("You can't add to that album any more"),
    ).not.toBeNull();
    await waitFor(() => {
      expect(
        requests.filter(
          (request) =>
            request.startsWith("GET") && !request.includes("filter=shared"),
        ),
      ).toHaveLength(2);
    });
  });

  it("a_full_album_says_so_without_a_retry", async () => {
    const { api } = server(() =>
      problem("Album limit", 409, "urn:stube:problem:photos:album-limit"),
    );
    mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    expect(
      await within(picker()).findByText("That album is full"),
    ).not.toBeNull();
    expect(
      within(picker()).queryByRole("button", { name: "Retry" }),
    ).toBeNull();
  });

  it("skipped_photos_are_worded_alike_and_already_present_apart", async () => {
    const { api } = server(() =>
      json({
        added: [asset(1)],
        skipped: [
          { id: asset(2), reason: "not-found" },
          { id: asset(3), reason: "forbidden" },
          { id: asset(4), reason: "already-present" },
        ],
      }),
    );
    const { ondone } = mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledWith(
        "Added 1 photo. 1 photo was already in the album. 2 photos couldn't be added.",
        [asset(2), asset(3)],
      );
    });
  });

  it("cancelling_and_failing_report_nothing_as_done", async () => {
    const { api } = server(() => problem("Down", 503));
    const { ondone } = mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    await within(picker()).findByRole("button", { name: "Retry" });

    await press("Cancel");

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    expect(ondone).not.toHaveBeenCalled();
  });

  it("more_than_the_limit_sends_no_request_and_says_why", async () => {
    const many = Array.from({ length: ADD_LIMIT + 1 }, (_, n) => asset(n + 1));
    const { api, sent } = server(added);
    mountAdd(api, many);
    await choose(/Album 1/);

    await press("Add");

    expect(
      await within(picker()).findByText("Choose up to 500 photos at a time"),
    ).not.toBeNull();
    expect(sent).toHaveLength(0);
  });

  it("create_then_add_creates_once_even_when_the_add_is_retried", async () => {
    const { api, sent, creates } = server((_, count) =>
      count === 1 ? problem("Down", 503) : added(),
    );
    const { ondone } = mountAdd(api);
    await screen.findByRole("dialog", { name: "Add to album" });
    await within(picker()).findByRole("radio", { name: /Album 1/ });
    await press("New album");
    await fireEvent.input(
      await screen.findByRole("textbox", { name: /Title/ }),
      {
        target: { value: "Holiday" },
      },
    );
    await fireEvent.click(screen.getByRole("button", { name: "Create album" }));
    await within(picker()).findByRole("button", { name: "Retry" });

    await press("Retry");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledWith("Added 3 photos.", []);
    });
    expect(creates).toHaveLength(1);
    expect(sent).toHaveLength(2);
    expect(sent[0]?.path).toBe(`/api/photos/v1/albums/${albumId(9)}/assets`);
    expect(sent[1]?.path).toBe(sent[0]?.path);
    expect(sent[1]?.key).toBe(sent[0]?.key);
    expect(sent[1]?.body).toBe(sent[0]?.body);
  });
});

describe("A late answer of a closed picker", () => {
  /**
   * Add A is sent and left pending; the picker is closed and opened again, and add B (the same
   * album and photos) is sent and left pending too. A answers last, B then fails in a way that may
   * pass. B's retry must carry B's own key and bytes.
   */
  async function lateAnswerThenRetry(answerA: () => Response) {
    let releaseA: (response: Response) => void = () => undefined;
    const heldA = new Promise<Response>((resolve) => {
      releaseA = resolve;
    });
    let releaseB: (response: Response) => void = () => undefined;
    const heldB = new Promise<Response>((resolve) => {
      releaseB = resolve;
    });
    const { api, sent } = server((_, count) =>
      count === 1 ? heldA : count === 2 ? heldB : added(),
    );
    const { ondone, view } = mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    await waitFor(() => {
      expect(sent).toHaveLength(1);
    });
    await view.rerender({ open: false });
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    });
    await view.rerender({ open: true });
    await choose(/Album 1/);
    await press("Add");
    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });

    releaseA(answerA());
    await new Promise((resolve) => setTimeout(resolve, 50));
    releaseB(problem("Down", 503));
    await within(picker()).findByRole("button", { name: "Retry" });
    return { api, sent, ondone, view };
  }

  it.each([
    ["a_success", () => added()],
    [
      "a_400",
      () => problem("Too many photos", 400, "urn:stube:problem:validation"),
    ],
  ])(
    "after_%s_of_the_old_add_the_new_adds_retry_keeps_its_key_and_bytes",
    async (_name, late) => {
      const { sent, ondone } = await lateAnswerThenRetry(late);

      await press("Retry");

      await waitFor(() => {
        expect(sent).toHaveLength(3);
        expect(ondone).toHaveBeenCalledTimes(1);
      });
      expect(sent[1]?.key).toMatch(/^"[^"]+"$/);
      expect(sent[1]?.key).not.toBe(sent[0]?.key);
      expect(sent[2]?.key).toBe(sent[1]?.key);
      expect(sent[2]?.body).toBe(sent[1]?.body);
    },
  );

  it("another_album_after_that_failure_renews_the_key", async () => {
    const { sent } = await lateAnswerThenRetry(() => added());

    await choose(/Album 2/);
    await press("Add");

    await waitFor(() => {
      expect(sent).toHaveLength(3);
    });
    expect(sent[2]?.path).not.toBe(sent[1]?.path);
    expect(sent[2]?.key).not.toBe(sent[1]?.key);
  });
});

describe("The key holder", () => {
  it("releasing_a_stale_key_keeps_the_held_one_and_the_current_key_clears_it", () => {
    let n = 0;
    const keys = createAddKeyHolder(() => `k${String(++n)}`);
    const held = keys.keyFor("album", ["a"]);

    keys.release("stale");
    expect(keys.keyFor("album", ["a"])).toBe(held);

    keys.release(held);
    expect(keys.keyFor("album", ["a"])).not.toBe(held);
  });
});

describe("addOutcome and addBlock", () => {
  const refused = (status: number, type: string) =>
    new ProblemError(
      { type, title: "Title", status },
      new Response(null, { status }),
    );

  it.each([
    ["no_answer_is_retried", new TypeError("offline"), { retry: true }],
    [
      "a_5xx_is_retried",
      refused(500, "urn:stube:problem:internal"),
      { retry: true },
    ],
    [
      "a_429_is_retried",
      refused(429, "urn:stube:problem:rate-limited"),
      { retry: true },
    ],
    [
      "a_running_request_is_retried",
      refused(409, "urn:stube:problem:conflict"),
      { retry: true },
    ],
    [
      "a_404_reads_the_albums_again",
      refused(404, "urn:stube:problem:not-found"),
      { refresh: true },
    ],
    [
      "a_403_reads_the_albums_again",
      refused(403, "urn:stube:problem:forbidden"),
      { refresh: true },
    ],
  ])("%s", (_name, error, expected) => {
    expect(addOutcome(error)).toMatchObject(expected);
  });

  it("a_full_album_and_a_refused_request_do_not_retry_or_refresh", () => {
    expect(
      addOutcome(refused(409, "urn:stube:problem:photos:album-limit")),
    ).toEqual({
      ok: false,
      message: "That album is full",
    });
    expect(addOutcome(refused(400, "urn:stube:problem:validation"))).toEqual({
      ok: false,
      message: "Title",
    });
  });

  it("not_found_and_forbidden_are_worded_alike", () => {
    expect(addOutcome(refused(404, "urn:stube:problem:not-found"))).toEqual(
      addOutcome(refused(403, "urn:stube:problem:forbidden")),
    );
  });

  it("the_limit_is_the_selection_cap_and_one_more_is_blocked_with_a_reason", () => {
    expect(ADD_LIMIT).toBe(SELECTION_CAP);
    expect(addBlock(ADD_LIMIT)).toBeNull();
    expect(addBlock(ADD_LIMIT + 1)).toBe("Choose up to 500 photos at a time");
  });
});
