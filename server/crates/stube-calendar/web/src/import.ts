import type { ModuleContext } from "@stube/sdk";
import { request } from "./api.ts";
import { local, type Schemas } from "./client.ts";
import { texts } from "./texts/index.ts";

/** The largest file that the server reads. */
export const MAX_BYTES = 32 << 20;
/** The server takes this long at most, and answers before. */
const WAIT = 210_000;

/** What an import would do, or did. */
export type Report = Schemas["CalendarImportReport"];
export type LeftOut = Schemas["CalendarImportLeftOut"];

export interface Choices {
  dry_run?: boolean;
  replace?: boolean;
  include_private?: boolean;
}

/** Sends a file. The same bytes go with the preview and with the import. */
export async function send(
  ctx: ModuleContext,
  calendar: string,
  file: ArrayBuffer,
  choices: Choices,
  signal?: AbortSignal,
): Promise<Report> {
  const query = new URLSearchParams();
  for (const [name, chosen] of Object.entries(choices))
    if (chosen) query.set(name, "true");
  const answer = await request(
    ctx,
    // eslint-disable-next-line stube/generated-client -- the body is a file, not JSON
    `/api/calendar/v1/calendars/${local(calendar)}/import?${query.toString()}`,
    {
      method: "POST",
      headers: { "Content-Type": "text/calendar" },
      body: file,
      ...(signal ? { signal } : {}),
    },
    WAIT,
  );
  return (await answer.json()) as Report;
}

/** What is left out, and why. */
export const leftOut = ({ reason, count }: LeftOut, number: string) => {
  const { one, many, why } = texts().import.reasons[reason];
  return { what: `${number} ${count === 1 ? one : many}`, why };
};
