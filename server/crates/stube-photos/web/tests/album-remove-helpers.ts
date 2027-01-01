import { fireEvent, screen, within } from "@testing-library/svelte";
import { albumPath } from "../src/albums.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
  photo,
  photoLabel,
} from "./albums-helpers.ts";

export const A = album(1).id;
export const UUID = A.slice(A.lastIndexOf(":") + 1);
export const REMOVE = `/api/photos/v1/albums/${UUID}/assets/remove`;
export const day = (n: number) =>
  photo(n, { taken_local: `2026-07-${String(10 + n)} 10:00:00.0` });
export const label = (n: number) =>
  photoLabel(`2026-07-${String(10 + n)} 10:00:00.0`);
export const grid = () =>
  screen.findByRole("listbox", { name: "Photos in this album" });
export const dialog = () => screen.queryByRole("dialog");
export const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 5; turn += 1)
    await new Promise((done) => setTimeout(done, 0));
};

export interface Sent {
  readonly key: string | null;
  readonly raw: string;
}
export interface Held {
  readonly promise: Promise<Response>;
  readonly resolve: (response: Response) => void;
}
export const held = (): Held => {
  let resolve: (response: Response) => void = () => undefined;
  const promise = new Promise<Response>((done) => {
    resolve = done;
  });
  return { promise, resolve };
};

/**
 * An album of photos 1..n that takes `POST …/assets/remove` as the server does: a photo that is
 * there is removed, any other is skipped as `not-found`. `answers` scripts the first answers instead.
 */
export function server(
  numbers: number[],
  answers: ((sent: Sent) => Response | Promise<Response>)[] = [],
  role = "owner",
  cover: string | null = null,
) {
  const present = [...numbers];
  const sent: Sent[] = [];
  let details = 0;
  const app = open(albumPath(A), {
    detail: () => {
      details += 1;
      return json(detailOf(1, { role, revision: 1 + sent.length, cover }));
    },
    assets: () => pageOf(present.map(day)),
    other: (url, init) => {
      if (url.pathname !== REMOVE || init?.method !== "POST") return undefined;
      const raw = typeof init.body === "string" ? init.body : "";
      const call: Sent = {
        key: new Headers(init.headers).get("idempotency-key"),
        raw,
      };
      sent.push(call);
      const scripted = answers[sent.length - 1];
      if (scripted) return scripted(call);
      const wanted = (JSON.parse(raw) as { assets: string[] }).assets;
      const removed = wanted.filter((id) =>
        present.some((n) => asset(n) === id),
      );
      for (const id of removed)
        present.splice(
          present.findIndex((n) => asset(n) === id),
          1,
        );
      return json({
        removed,
        skipped: wanted
          .filter((id) => !removed.includes(id))
          .map((id) => ({ id, reason: "not-found" })),
      });
    },
  });
  return { app, sent, present, details: () => details };
}

/** Opens the viewer on photo `n` (1-based position) and returns it. */
export async function viewer(position: number, name: string) {
  const list = await grid();
  for (let step = 1; step < position; step += 1)
    await fireEvent.keyDown(list, { key: "ArrowRight" });
  await fireEvent.keyDown(list, { key: "Enter" });
  return screen.findByRole("dialog", { name });
}
export const removeButton = (view: HTMLElement) =>
  within(view).getByRole("button", { name: "Remove from album" });
