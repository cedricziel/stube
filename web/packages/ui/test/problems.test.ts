import { ProblemError } from "@stube/sdk";
import { afterEach, describe, expect, it } from "vitest";
import { inPageLanguage } from "@stube/ui";
import { du, sie } from "../src/texts/problems-de.ts";
import { loadProblemWords } from "../src/texts/problems.ts";
import { translateWindow } from "../src/texts/window.ts";
import { sayingDu } from "./german.ts";

afterEach(() => loadProblemWords("en"));

const refused = (type: string) =>
  new ProblemError(
    {
      type,
      title: "Refused",
      detail: "Too late.",
      errors: [{ pointer: "/title", detail: "must not be empty" }],
    },
    new Response(null, { status: 409 }),
  );

describe("the server's problems in the language of a window", () => {
  it("words_a_known_problem_and_quotes_another", async () => {
    const el = document.createElement("div");
    expect(await translateWindow(el, "de")).toMatchObject({
      loading: "Wird geladen",
    });
    expect(el.lang).toBe("de");

    expect(
      inPageLanguage(refused("urn:stube:problem:rate-limited")).title,
    ).toBe("Zu oft versucht");
    expect(
      inPageLanguage(refused("urn:stube:problem:blobs:storage-unavailable"))
        .detail,
    ).toBe(
      "Der Speicher ist gerade nicht verfügbar. Versuche es später noch einmal.",
    );
    const missing = inPageLanguage(refused("urn:stube:problem:not-found"));
    expect(missing.title).toBe("Das wurde nicht gefunden");
    expect(missing.detail).toBe("Der Server meldet: „Too late.“");
    const other = inPageLanguage(refused("urn:stube:problem:calendar:odd"));
    expect(other).toMatchObject({
      type: "urn:stube:problem:calendar:odd",
      status: 409,
      title: "Das ging nicht: „Refused“",
      detail: "Der Server meldet: „Too late.“",
    });
    expect(other.errors).toEqual([
      {
        pointer: "/title",
        detail: "Der Server meldet: „must not be empty“",
      },
    ]);
  });

  it("leaves_an_english_window_as_it_is", () => {
    const el = document.createElement("div");
    expect(translateWindow(el, "en-GB")).toBeNull();
    expect(el.lang).toBe("");
    const problem = refused("urn:stube:problem:rate-limited");
    expect(inPageLanguage(problem)).toBe(problem);
  });

  it("never_says_du_to_a_person_who_chose_sie", () => {
    expect(sayingDu(du)).not.toBeNull();
    expect(sayingDu(sie)).toBeNull();
  });
});
