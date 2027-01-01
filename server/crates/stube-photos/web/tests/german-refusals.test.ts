/** What a request that did not work says on a German page. */
import { ProblemError } from "@stube/sdk";
import { translateWindow } from "@stube/ui";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { getAlbum } from "../src/albums.ts";
import { clientOf } from "../src/client.ts";
import { loadTexts } from "../src/texts/index.ts";
import { throwProblem } from "../src/timeline.ts";

const speak = async (locale: string): Promise<void> => {
  await translateWindow(document.createElement("div"), locale, loadTexts);
};
const explained = (slug: string, title: string, status: number) =>
  new Response(
    JSON.stringify({ type: `urn:stube:problem:${slug}`, title, status }),
    {
      status,
      headers: { "content-type": "application/problem+json" },
    },
  );
const unexplained = () =>
  new Response("no", { status: 502, statusText: "Bad Gateway" });

async function refused(response: Response): Promise<ProblemError> {
  const api = {
    fetch: () => Promise.resolve(response),
    mediaUrl: (path: string) => path,
  };
  const error: unknown = await getAlbum(
    api,
    "stube:photos:album:1",
    new AbortController().signal,
  ).catch((thrown: unknown) => thrown);
  if (!(error instanceof ProblemError)) throw new Error("no problem");
  return error;
}

describe("Refusals on a German page", () => {
  beforeEach(() => speak("de"));
  afterEach(() => speak("en"));

  it("says_in_german_why_the_server_refused", async () => {
    expect((await refused(explained("not-ready", "Starting", 503))).title).toBe(
      "Stube startet noch",
    );
  });

  it("names_in_german_what_failed_when_the_server_does_not_explain", async () => {
    const problem = await refused(unexplained());

    expect(problem.title).toBe("Das Album konnte nicht geladen werden");
    expect(problem.detail).toBeUndefined();
  });

  it("keeps_the_english_status_line_to_itself", async () => {
    const problem: unknown = await throwProblem(unexplained()).catch(
      (thrown: unknown) => thrown,
    );

    expect((problem as ProblemError).detail).toBeUndefined();
  });

  it("shows_the_status_number_for_a_request_that_names_no_failure", async () => {
    const api = {
      fetch: () => Promise.resolve(unexplained()),
      mediaUrl: (path: string) => path,
    };

    const error: unknown = await clientOf(api)
      .GET("/api/photos/v1/albums", { params: { query: {} } })
      .catch((thrown: unknown) => thrown);

    expect((error as ProblemError).title).toBe("HTTP 502");
  });

  it("leaves_an_english_page_as_it_was", async () => {
    await speak("en");

    expect((await refused(explained("not-ready", "Starting", 503))).title).toBe(
      "Starting",
    );
    expect((await refused(unexplained())).title).toBe(
      "The album could not be loaded",
    );
  });
});
