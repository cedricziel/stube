import { fireEvent, screen, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import { album, asset, detailOf, json, open, pageOf, problem } from "./albums-helpers.ts";
import { A, UUID, day, grid, label, settle } from "./album-remove-helpers.ts";

export { A, UUID, day, grid, label, settle };
export const COVER_BUTTON = "Set as album cover";

/** What one PATCH carried, as sent. */
export interface Sent {
  readonly ifMatch: string | null;
  readonly key: string | null;
  readonly raw: string;
}

export type Scripted = (sent: Sent, count: number) => Response | Promise<Response> | undefined;

/** The photo `n`'s global id, as the cover is chosen by. */
export const id = asset;

/**
 * An album of photos 1..`count` that takes `PATCH /albums/{id}` as the server does: `If-Match`
 * against the revision (412 when it has moved on), the cover set from the body. `script` answers a
 * PATCH instead of the server, `count` being the number of PATCHes so far; `elsewhere` is another
 * device writing: it changes the album behind the screen's back.
 */
export function server(
  options: {
    count?: number;
    role?: string;
    cover?: string | null;
    script?: Scripted;
    /** Answers `GET /albums/{id}` instead of the server, `count` being the reads so far. */
    read?: (count: number) => Response | Promise<Response> | undefined;
  } = {},
) {
  const state = {
    cover: options.cover === undefined ? asset(1) : options.cover,
    title: "Album 1",
    revision: 1,
  };
  const patches: Sent[] = [];
  let reads = 0;
  const count = options.count ?? 3;
  const read = () =>
    detailOf(1, {
      cover: state.cover,
      title: state.title,
      revision: state.revision,
      role: options.role ?? "owner",
    });
  const app = open(albumPath(A), {
    albums: () =>
      pageOf([album(1, { title: state.title, cover: state.cover, role: options.role ?? "owner" })]),
    detail: () => {
      reads += 1;
      return options.read?.(reads) ?? json(read());
    },
    assets: () => pageOf(Array.from({ length: count }, (_, index) => day(index + 1))),
    other: (url, init) => {
      if (init?.method !== "PATCH" || !url.pathname.endsWith(UUID)) return undefined;
      const headers = new Headers(init.headers);
      const sent: Sent = {
        ifMatch: headers.get("if-match"),
        key: headers.get("idempotency-key"),
        raw: typeof init.body === "string" ? init.body : "",
      };
      patches.push(sent);
      const scripted = options.script?.(sent, patches.length);
      if (scripted) return scripted;
      if (sent.ifMatch !== `"${String(state.revision)}"`)
        return problem("Precondition failed", 412, "urn:stube:problem:precondition-failed");
      const body = JSON.parse(sent.raw) as { cover?: string | null; title?: string };
      if (body.cover !== undefined) state.cover = body.cover;
      if (body.title !== undefined) state.title = body.title;
      state.revision += 1;
      return json(read());
    },
  });
  return {
    app,
    state,
    patches,
    reads: () => reads,
    /** What the server answers once the cover is `change`: the album as it is then. */
    answer(change: { cover?: string | null; title?: string }) {
      Object.assign(state, change);
      state.revision += 1;
      return json(read());
    },
    /** Another device edits the album: the revision moves on, the screen has not read it. */
    elsewhere(change: { cover?: string | null; title?: string }) {
      Object.assign(state, change);
      state.revision += 1;
    },
  };
}

/** Opens the viewer on the photo at `position` (1-based) and returns it. */
export async function viewer(position: number) {
  const list = await grid();
  for (let step = 1; step < position; step += 1)
    await fireEvent.keyDown(list, { key: "ArrowRight" });
  await fireEvent.keyDown(list, { key: "Enter" });
  return screen.findByRole("dialog", { name: label(position) });
}

export const coverButton = (view: HTMLElement) =>
  within(view).getByRole("button", { name: COVER_BUTTON });

/** The `src` of the first list entry's cover image. */
export const listCover = (): string | null =>
  screen.getAllByRole("listitem")[0]?.querySelector("img")?.getAttribute("src") ?? null;
