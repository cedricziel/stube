import type { ModuleContext } from "@stube/sdk";
import { request } from "./api.ts";
import { local, type Schemas } from "./client.ts";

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

const words: Record<LeftOut["reason"], [one: string, many: string, why: string]> = {
  private: [
    "event marked private",
    "events marked private",
    "They stay out of a calendar that others can see unless you include them.",
  ],
  task: ["task", "tasks", "A calendar holds only events."],
  journal: ["journal entry", "journal entries", "A calendar holds only events."],
  repeated: [
    "repeated event",
    "repeated events",
    "The file has the same event before.",
  ],
  too_large: [
    "event that is too large",
    "events that are too large",
    "They have more text or changed days than Stube can store.",
  ],
  unreadable: [
    "damaged entry",
    "damaged entries",
    "Stube cannot read them. Look at them in the other calendar.",
  ],
  other: ["other entry", "other entries", "They are not events."],
};

/** What is left out, and why. */
export const leftOut = ({ reason, count }: LeftOut, number: string) => {
  const [one, many, why] = words[reason];
  return { what: `${number} ${count === 1 ? one : many}`, why };
};
