import { placeOf } from "../place.ts";
import { texts } from "../texts/index.ts";
import type { Hit } from "./details.ts";

/** The day a line is about, written as UTC so that no time zone moves it. */
function dayOf(day: string, locale: string | readonly string[], now: Date) {
  const at = new Date(`${day}T00:00:00Z`);
  if (Number.isNaN(at.getTime())) return undefined;
  return new Intl.DateTimeFormat(locale, {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(at.getUTCFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
    timeZone: "UTC",
  }).format(at);
}

/**
 * The second line of a result in the reader's language: its day, what a person wrote and where
 * it is kept. English is the server's own line. So is the line of a server that sends no parts,
 * or parts this page does not know.
 */
export function resultLine(
  hit: Hit,
  locale: string | readonly string[],
  now = new Date(),
): string | undefined {
  const { line } = hit;
  const { places } = texts().launcher;
  const place =
    line?.place === "named"
      ? line.place_name
      : places && line?.place && places[line.place];
  if (!line || !places || typeof place !== "string") return placeOf(hit);
  let when: string | undefined;
  if (line.day) {
    const day = dayOf(line.day, locale, now);
    if (!day) return placeOf(hit);
    const time = [line.time, line.zone].filter(Boolean).join(" ");
    when = time ? `${day}, ${time}` : day;
  }
  return [when, line.about, place].filter(Boolean).join(" · ");
}
