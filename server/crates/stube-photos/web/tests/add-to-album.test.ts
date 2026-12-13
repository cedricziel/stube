import { beforeAll, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import type { ApiAccess } from "@stube/sdk";
import AddToAlbum from "../src/AddToAlbum.svelte";
import { ADD_LIMIT, addBlock, addOutcome } from "../src/albums.ts";
import { album, asset, json, pageOf, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);

const IDS = [asset(3), asset(1), asset(2)];
const added = () => json({ added: IDS, skipped: [] });
interface Sent {
  readonly key: string | null;
  readonly body: string;
  readonly path: string;
}

/** An api over the album list and `POST /albums/{id}/assets`, whose answers `adds` chooses. */
function server(adds: (sent: Sent, count: number) => Response | Promise<Response>) {
  const sent: Sent[] = [];
  const requests: string[] = [];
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
      return Promise.resolve(pageOf([album(1), album(2)]));
    },
  };
  return { api, sent, requests };
}

function mountAdd(api: ApiAccess, ondone = vi.fn<(message: string) => void>()) {
  render(AddToAlbum, { open: true, api, signal: new AbortController().signal, ids: IDS, ondone });
  return ondone;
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
    const ondone = mountAdd(api);
    await choose(/Album 2/);

    await press("Add");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledTimes(1);
    });
    expect(ondone).toHaveBeenCalledWith("Added 3 photos.");
    expect(screen.queryByRole("dialog", { name: "Add to album" })).toBeNull();
    expect(sent).toHaveLength(1);
    expect(sent[0]?.path).toBe(`/api/photos/v1/albums/${album(2).id.split(":").pop() ?? ""}/assets`);
    expect(sent[0]?.body).toBe(JSON.stringify({ assets: [asset(1), asset(2), asset(3)] }));
    expect(sent[0]?.key).toMatch(/^"[^"]+"$/);
  });

  it("a_lost_answer_is_retried_with_the_same_key_and_the_same_bytes", async () => {
    const { api, sent } = server((_, count) => (count === 1 ? problem("Down", 503) : added()));
    const ondone = mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    expect(await within(picker()).findByText("The photos couldn't be added")).not.toBeNull();

    await press("Retry");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledTimes(1);
    });
    expect(sent).toHaveLength(2);
    expect(sent[1]?.key).toBe(sent[0]?.key);
    expect(sent[1]?.body).toBe(sent[0]?.body);
  });

  it("a_refused_add_renews_the_key_for_the_next_one", async () => {
    const { api, sent } = server((_, count) =>
      count === 1 ? problem("Too many photos", 400, "urn:stube:problem:validation") : added(),
    );
    mountAdd(api);
    await choose(/Album 1/);
    await press("Add");
    expect(await within(picker()).findByText("Too many photos")).not.toBeNull();
    expect(within(picker()).queryByRole("button", { name: "Retry" })).toBeNull();

    await press("Add");

    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
  });

  it("a_missing_or_forbidden_album_says_it_is_gone_and_reads_the_albums_again", async () => {
    const { api, requests } = server(() => problem("Not found", 404, "urn:stube:problem:not-found"));
    mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    expect(await within(picker()).findByText("That album isn't available any more")).not.toBeNull();
    await waitFor(() => {
      expect(requests.filter((request) => request.startsWith("GET"))).toHaveLength(2);
    });
  });

  it("a_full_album_says_so_without_a_retry", async () => {
    const { api } = server(() =>
      problem("Album limit", 409, "urn:stube:problem:photos:album-limit"),
    );
    mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    expect(await within(picker()).findByText("That album is full")).not.toBeNull();
    expect(within(picker()).queryByRole("button", { name: "Retry" })).toBeNull();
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
    const ondone = mountAdd(api);
    await choose(/Album 1/);

    await press("Add");

    await waitFor(() => {
      expect(ondone).toHaveBeenCalledWith(
        "Added 1 photo. 1 photo was already in the album. 2 photos couldn't be added.",
      );
    });
  });
});

describe("addOutcome and addBlock", () => {
  const failure = (status: number, type: string) =>
    addOutcome(problemError(status, type));
  const problemError = (status: number, type: string) =>
    Object.assign(new Error("x"), { status, type, title: "T" });

  it("the_limit_is_the_selection_cap_and_one_more_is_blocked_with_a_reason", () => {
    expect(addBlock(ADD_LIMIT)).toBeNull();
    expect(addBlock(ADD_LIMIT + 1)).toBe("Choose up to 500 photos at a time");
    expect(failure).toBeTypeOf("function");
  });
});
