/** A request says in English what failed; German has every one of those titles. */
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { de } from "../src/texts/de.ts";

const src = join(dirname(fileURLToPath(import.meta.url)), "../src");

describe("Failure titles in German", () => {
  it("has_every_title_a_request_can_show", () => {
    const titles = readdirSync(src)
      .filter((name) => name.endsWith(".ts") && name !== "library-notes.ts")
      .flatMap(
        (name) =>
          readFileSync(join(src, name), "utf8").match(
            /(?<=")(The|Could not) [^"\n]*(could not|leave)[^"\n]*(?=")/g,
          ) ?? [],
      );

    expect(titles.length).toBeGreaterThan(10);
    expect(titles.filter((title) => !de.failures?.[title])).toEqual([]);
  });
});
