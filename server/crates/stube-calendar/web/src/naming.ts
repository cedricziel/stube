import { swatches } from "@stube/ui";
import type { Calendar } from "./api.ts";
import type { Texts } from "./texts/index.ts";

/** The first colour that this person does not see yet. */
export const freeColour = (places: readonly Calendar[]) =>
  swatches.find((name) => places.every(({ colour }) => colour !== name));

/** The colour choices of a calendar form. */
export function colourChoices(
  t: Texts,
  calendar: Calendar | undefined,
  own: boolean,
) {
  const theirs = calendar?.calendar_colour ?? calendar?.colour;
  return [
    ...(own && theirs
      ? [
          {
            value: "calendar" as const,
            label: t.naming.own(t.naming.colours[theirs]),
            swatch: theirs,
          },
        ]
      : []),
    ...swatches.map((value) => ({
      value,
      label: t.naming.colours[value],
      swatch: value,
    })),
  ];
}
