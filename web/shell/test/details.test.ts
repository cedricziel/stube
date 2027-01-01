import { describe, expect, it } from "vitest";
import { Details, type Hit } from "../src/launcher/details.ts";
import { resultLine } from "../src/launcher/line.ts";
import { folderOf, placeOf, titleOf } from "../src/place.ts";
import { loadTexts } from "../src/texts/index.ts";

const uuid = (n: number) => `0190aa00-0000-7000-8000-00000000000${String(n)}`;
const hit = (type: string, n = 1, extra: Partial<Hit> = {}): Hit => ({
  id: `stube:${type.replace("/", ":")}:${uuid(n)}`,
  type,
  title: "Title",
  icon: "file-text",
  snippet: "",
  deep_link: "/",
  ...extra,
});

/** A server answering by path, and what it was asked. */
function server(answers: Record<string, unknown>) {
  const asked: string[] = [];
  const api = {
    fetch: (url: string) => {
      asked.push(url);
      const found = answers[url.split("?")[0] ?? ""];
      return Promise.resolve(
        found === undefined
          ? new Response("{}", { status: 404 })
          : Response.json(found),
      );
    },
    mediaUrl: (path: string) => `/media${path}`,
  };
  return { api, asked };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 20));

async function lineOf(details: Details, wanted: Hit) {
  details.want(wanted);
  await settled();
  return details.of(wanted).line;
}

describe("what a search row can say more", () => {
  it("writes_the_wall_clock_date_of_a_photo_without_shifting_it", async () => {
    const { api } = server({
      [`/api/photos/v1/assets/${uuid(1)}`]: {
        taken_local: "2026-07-12T23:30:00Z",
      },
    });
    const details = new Details(api, "de-DE");
    const photo = hit("photos/asset");
    expect(await lineOf(details, photo)).toBe("12.07.2026");
    expect(details.picture(photo)).toBe(
      `/media/api/photos/v1/assets/${uuid(1)}/thumbnail/thumb`,
    );
  });

  it("describes_albums_from_one_list_and_names_who_shared_them", async () => {
    const owner = `stube:core:account:${uuid(9)}`;
    const summary = (n: number, role: string) => ({
      id: `stube:photos:album:${uuid(n)}`,
      count: n,
      cover: n === 1 ? `stube:photos:asset:${uuid(7)}` : null,
      role,
      owner,
    });
    const { api, asked } = server({
      "/api/photos/v1/albums": {
        items: [summary(1, "owner"), summary(2, "viewer")],
      },
      "/api/v1/household/members": {
        items: [{ id: owner, display_name: "Kim" }],
      },
    });
    const details = new Details(api, "en-GB");
    const mine = hit("photos/album", 1);
    const theirs = hit("photos/album", 2);
    details.want(mine);
    details.want(theirs);
    await settled();
    expect(details.of(mine).line).toBe("1 item");
    expect(details.picture(mine)).toContain(`/assets/${uuid(7)}/`);
    expect(details.of(theirs).line).toBe("2 items · Shared by Kim");
    expect(details.picture(theirs)).toBeNull();
    expect(asked.filter((url) => url.includes("/albums"))).toHaveLength(1);
  });

  it("says_what_the_search_already_sent_and_asks_nothing", async () => {
    const { api, asked } = server({});
    const details = new Details(api, "en-GB");
    const file = hit("files/file", 1, { subtitle: "Home › Docs" });
    expect(details.of(file).line).toBe("Home › Docs");
    expect(await lineOf(details, file)).toBe("Home › Docs");
    // A file with nothing above it that this person may view stays plain.
    expect(await lineOf(details, hit("files/file", 2))).toBeUndefined();
    expect(asked).toEqual([]);
  });

  it("names_whose_space_it_is_without_reading_the_path", async () => {
    const { api } = server({});
    const details = new Details(api, "de");
    const owner_name = "Robin › K/S";
    const deep = hit("files/file", 1, {
      subtitle: "what an older page shows",
      shared_space: { owner_name, folders: ["Verträge", "K: 1 › 2"] },
    });
    const top = { shared_space: { owner_name, folders: [] } };
    const unnamed = { shared_space: { folders: [] } };
    const below = { shared_space: { folders: ["Docs"] } };
    const whole = {
      title: "x",
      shared_space: { ...top.shared_space, itself: true },
    };
    expect(details.of(deep).line).toBe("Robin › K/S › Verträge › K: 1 › 2");
    expect(folderOf(deep)).toBe("K: 1 › 2");
    expect(folderOf(top)).toBe("Robin › K/S's files");
    expect(folderOf(unnamed)).toBe("Shared files");
    expect(titleOf(whole)).toBe("Robin › K/S's files");
    expect(titleOf({ ...top, title: "Brief" })).toBe("Brief");
    await loadTexts("de");
    try {
      expect(details.of(deep).line).toBe("Robin › K/S › Verträge › K: 1 › 2");
      expect(folderOf(top)).toBe("Dateien von Robin › K/S");
      expect(folderOf(unnamed)).toBe("Geteilte Dateien");
      expect(placeOf(below)).toBe("Geteilte Dateien › Docs");
      expect(titleOf(whole)).toBe("Dateien von Robin › K/S");
    } finally {
      await loadTexts("en");
    }
  });

  it("names_the_own_space_in_the_language_of_the_person", async () => {
    const { api } = server({});
    const details = new Details(api, "de");
    const path = "Home › Home › Docs";
    const mine = hit("files/file", 1, { subtitle: path, in_own_space: true });
    const root = { subtitle: "Home", in_own_space: true };
    // Another person's space, or a shared one that is called so.
    const other = hit("files/file", 2, { subtitle: path });
    expect(details.of(mine).line).toBe(path);
    await loadTexts("de");
    try {
      expect(details.of(mine).line).toBe("Eigene Dateien › Home › Docs");
      expect(details.of(other).line).toBe(path);
      expect(folderOf(root)).toBe("Eigene Dateien");
      expect(folderOf(mine)).toBe("Docs");
      expect(folderOf({ subtitle: "Home" })).toBe("Home");
      expect(folderOf({})).toBeUndefined();
    } finally {
      await loadTexts("en");
    }
  });

  it("builds_the_line_of_an_event_and_a_contact_in_german", async () => {
    const subtitle = "The line of the server";
    const now = new Date("2026-12-31T12:00:00Z");
    const shown = (line: NonNullable<Hit["line"]> | null, locale = "de") =>
      resultLine(hit("calendar/event", 1, { subtitle, line }), locale, now);
    const day = "2027-03-23";
    const event = { day, time: "10:00", place: "household" };
    expect(shown(event)).toBe(subtitle);
    try {
      for (const locale of ["de", "de-x-formal"]) {
        await loadTexts(locale);
        for (const [line, german] of [
          [{ day: "2026-12-31", place: "private" }, "Do., 31. Dez. · Privat"],
          [event, "Di., 23. März 2027, 10:00 · Haushalt"],
          [
            {
              ...event,
              zone: "Asia/Tokyo",
              place: "named",
              place_name: "Private",
            },
            "Di., 23. März 2027, 10:00 Asia/Tokyo · Private",
          ],
          [{ about: "Private", place: "private" }, "Private · Privat"],
          [{ place: "household" }, "Haushalt"],
          // An older server, and words this page does not know.
          [null, subtitle],
          [{}, subtitle],
          [{ place: "planet" }, subtitle],
          [{ place: "named" }, subtitle],
          [{ day: "soon", place: "private" }, subtitle],
        ] as const)
          expect(shown(line, locale)).toBe(german);
      }
    } finally {
      await loadTexts("en");
    }
  });

  it("leaves_a_refused_or_unknown_row_plain_and_asks_once", async () => {
    const { api, asked } = server({});
    const details = new Details(api, "en-GB");
    const gone = hit("photos/asset", 3);
    expect(await lineOf(details, gone)).toBeUndefined();
    expect(await lineOf(details, gone)).toBeUndefined();
    expect(asked).toHaveLength(1);
    expect(await lineOf(details, hit("notes/note"))).toBeUndefined();
    expect(asked).toHaveLength(1);
  });

  it("asks_at_most_four_at_a_time_and_again_after_a_cancel", async () => {
    let open = 0;
    let most = 0;
    let asked = 0;
    const details = new Details(
      {
        fetch: (_url: string, init?: RequestInit) => {
          asked += 1;
          most = Math.max(most, ++open);
          return new Promise<Response>((resolve, reject) => {
            const done = (act: () => void) => {
              open -= 1;
              act();
            };
            const timer = setTimeout(() => {
              done(() => {
                resolve(Response.json({ taken_local: "2026-01-01T00:00:00Z" }));
              });
            }, 5);
            init?.signal?.addEventListener("abort", () => {
              clearTimeout(timer);
              done(() => {
                reject(new DOMException("aborted", "AbortError"));
              });
            });
          });
        },
        mediaUrl: (path: string) => path,
      },
      "en-GB",
    );
    const photos = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => hit("photos/asset", n));
    for (const photo of photos) details.want(photo);
    await new Promise((resolve) => setTimeout(resolve, 0));
    details.cancel();
    await settled();
    // The four that had started were stopped, and the four queued were never sent.
    expect(asked).toBe(4);
    for (const photo of photos) details.want(photo);
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(most).toBe(4);
    const [last] = photos.slice(-1);
    if (!last) throw new Error("no photo");
    expect(details.of(last).line).toBe("1 Jan 2026");
  });

  it("waits_until_typing_has_paused", async () => {
    const { api, asked } = server({});
    const details = new Details(api, "en-GB");
    details.hold(40);
    details.want(hit("photos/asset", 1));
    await settled();
    expect(asked).toEqual([]);
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(asked.length).toBeGreaterThan(0);
  });
});
