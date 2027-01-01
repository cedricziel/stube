import { expect } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";

import { album, detailOf, json, pageOf, problem } from "./albums-helpers.ts";

export const A = album(1).id;
export const UUID_A = A.slice(A.lastIndexOf(":") + 1);

/** What one PATCH carried, as sent. */
export interface Sent {
  readonly ifMatch: string | null;
  readonly key: string | null;
  readonly raw: string;
}

/**
 * A server with one album: `GET` answers what it holds, `PATCH` holds `If-Match` against its
 * revision. `fail` answers a PATCH instead of the server, `count` being the number of PATCHes so far.
 */
export function album1(
  fail?: (count: number) => Response | Promise<Response> | undefined,
) {
  const state = { title: "Album 1", description: "By the sea", revision: 1 };
  const patches: Sent[] = [];
  const read = () =>
    detailOf(1, { ...state, updated_at: "2026-07-12T11:00:00Z" });
  const options = {
    albums: () => pageOf([album(2), album(1)]),
    detail: () => json(read()),
    other: (url: URL, init?: RequestInit) => {
      if (init?.method !== "PATCH" || !url.pathname.endsWith(UUID_A))
        return undefined;
      const headers = new Headers(init.headers);
      const sent = {
        ifMatch: headers.get("if-match"),
        key: headers.get("idempotency-key"),
        raw: typeof init.body === "string" ? init.body : "",
      };
      patches.push(sent);
      const failed = fail?.(patches.length);
      if (failed) return failed;
      if (sent.ifMatch !== `"${String(state.revision)}"`)
        return problem(
          "Precondition failed",
          412,
          "urn:stube:problem:precondition-failed",
        );
      Object.assign(state, JSON.parse(sent.raw) as object);
      state.revision += 1;
      return json(read());
    },
  };
  return { state, patches, options };
}

export const heading = (name: string) =>
  screen.findByRole("heading", { level: 1, name });
export const editButton = () =>
  screen.getByRole("button", { name: "Edit album" });
export async function openEdit() {
  editButton().focus();
  await fireEvent.click(editButton());
  return screen.findByRole("dialog", { name: "Edit album" });
}
export const field = (dialog: HTMLElement, name: string) =>
  within(dialog).getByRole<HTMLInputElement>("textbox", { name });
export const type = (dialog: HTMLElement, name: string, value: string) =>
  fireEvent.input(field(dialog, name), { target: { value } });
export const save = (dialog: HTMLElement) =>
  fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
export const alert = (dialog: HTMLElement) =>
  waitFor(() => {
    const text = within(dialog).getByRole("alert").textContent;
    expect(text).not.toBe("");
    return text;
  });
