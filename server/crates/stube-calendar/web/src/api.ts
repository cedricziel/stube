import { ProblemError, type ModuleContext } from "@stube/sdk";
import type { Fields } from "./form.ts";
import type { Occurrence } from "./month.ts";

export const base = "/api/calendar/v1/events";
/** The route while the form is open, so that Back has a step to close it. */
export const FORM = "/form";
export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
) {
  // A change locks the page until it is answered, so that wait has an end.
  const late = new AbortController();
  const timer =
    init &&
    setTimeout(() => {
      late.abort();
    }, 30_000);
  let response: Response;
  try {
    response = await ctx.api.fetch(path, {
      ...init,
      signal: init ? AbortSignal.any([ctx.signal, late.signal]) : ctx.signal,
    });
  } finally {
    clearTimeout(timer);
  }
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}

/**
 * The sign-in of this page ended. When another tab has signed in since, the server refuses
 * changes from here by their token.
 */
export const signedOut = (error: unknown) =>
  error instanceof ProblemError &&
  (error.status === 401 || error.type === "urn:stube:problem:web:csrf-failed");

/** An event, or one day of it, as the form opens it. */
export interface Opened {
  id: string;
  /** The day alone. None for the whole event. */
  recurrence: string | null;
  repeats: boolean;
  /** The day that the person chose it on, for the words of the form. */
  day: string;
  title: string;
  etag: string;
  /** None when these fields cannot say what the event is. */
  event: Fields | null;
  has_reminder: boolean;
}

/** Where a request about an event goes, or about the day of it that is open. */
export const path = ({ id }: Pick<Opened, "id">) =>
  base + "/" + id.slice("stube:calendar:event:".length);
export const dayPath = (opened: Pick<Opened, "id" | "recurrence">) =>
  path(opened) +
  (opened.recurrence === null
    ? ""
    : "?" +
      new URLSearchParams({
        recurrence_id: opened.recurrence,
      }).toString());

type Asked = Pick<Opened, "id" | "recurrence" | "repeats" | "day" | "title">;

export async function read(ctx: ModuleContext, asked: Asked): Promise<Opened> {
  const { etag, event, has_reminder } = (await (
    await request(ctx, dayPath(asked))
  ).json()) as Pick<Opened, "etag" | "event" | "has_reminder">;
  const { id, recurrence, repeats, day, title } = asked;
  return {
    ...{ id, recurrence, repeats, day, etag, event, has_reminder },
    title: event?.title === "" ? title : (event?.title ?? title),
  };
}

/** What to open for a row of the day list. */
export const asked = (row: Occurrence, whole: boolean): Asked => ({
  id: row.id,
  // A day without its series is still a day of its own.
  recurrence: whole ? null : row.recurrence_id,
  repeats: row.repeats,
  day: row.start.slice(0, 10),
  title: row.title || "Untitled",
});
