import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { nearEnd } from "./near-end.ts";
import {
  asset,
  json,
  open,
  photo,
  problem,
  type Options,
} from "./albums-helpers.ts";
import { de } from "../src/texts/de.ts";
import { peopleEn } from "../src/texts/people-en.ts";

beforeAll(polyfillDialog);

const uuid = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const person = (n: number, name: string | null, revision = 1) => ({
  id: `stube:photos:person:${uuid(n)}`,
  name,
  hidden: false,
  revision,
  cover: {
    face: `stube:photos:face:${uuid(n + 100)}`,
    asset: asset(n),
    box: { x: 0, y: 0, width: 1, height: 1 },
  },
});
const ANNA = person(1, "Anna");
const STRANGER = person(2, null);
const pathOf = (who: { id: string }) => `/person/${encodeURIComponent(who.id)}`;
const PERSONS = "/api/photos/v1/persons";

const status = (enabled: boolean | null) =>
  json({
    intelligence: {
      semantic: { enabled: false, reading: false },
      ...(enabled === null ? {} : { faces: { enabled } }),
    },
  });

interface Server {
  /** `null` for an older server, which says nothing about faces. */
  faces?: boolean | null;
  people?: (url: URL) => Response;
  one?: (init?: RequestInit) => Response;
}
/** A server whose household recognises faces, unless told otherwise. */
const server =
  ({ faces = true, people, one }: Server = {}): NonNullable<Options["other"]> =>
  (url, init) => {
    if (url.pathname === "/api/photos/v1/status") return status(faces);
    if (url.pathname === PERSONS)
      return (
        people?.(url) ?? json({ items: [ANNA, STRANGER], next_cursor: null })
      );
    if (url.pathname.startsWith(`${PERSONS}/`))
      return (
        one?.(init) ?? json(url.pathname.endsWith(uuid(2)) ? STRANGER : ANNA)
      );
    return undefined;
  };
const asked = (app: ReturnType<typeof open>, prefix: string) =>
  app.requests.filter((request) => request.startsWith(prefix));
const sections = () =>
  screen.findByRole("navigation", { name: "Photos sections" });

describe("The People screen", () => {
  it("shows_the_people_and_opens_the_photos_of_one", async () => {
    const app = open("/people", { other: server() });

    const anna = await screen.findByRole("button", { name: "Anna" });
    expect(screen.getByRole("button", { name: "Who is this?" })).toBeTruthy();
    expect(anna.querySelector("img")?.getAttribute("src")).toContain(
      `/faces/${uuid(101)}/thumbnail`,
    );

    await fireEvent.click(anna);
    expect(app.ctx.calls.navigate).toEqual([
      { path: pathOf(ANNA), replace: false },
    ]);
  });

  it("is_offered_where_faces_are_recognised", async () => {
    const app = open("/", { other: server() });

    await fireEvent.click(
      await within(await sections()).findByRole("button", { name: "People" }),
    );

    expect(app.ctx.calls.navigate).toEqual([
      { path: "/people", replace: false },
    ]);
  });

  it.each([
    ["faces_off", false],
    ["hidden_without_intelligence", null],
  ])("is_not_offered_%s", async (_, faces) => {
    const app = open("/", { other: server({ faces }) });
    await waitFor(() => {
      expect(asked(app, "/api/photos/v1/status")).toHaveLength(1);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(
      within(await sections()).queryByRole("button", { name: "People" }),
    ).toBeNull();
  });

  it("faces_off_shows_explanation", async () => {
    open("/people", {
      other: server({
        faces: false,
        people: () => json({ items: [], next_cursor: null }),
      }),
    });

    expect(await screen.findByText("Face recognition is off")).toBeTruthy();
    expect(
      screen.getByText(/An admin of the household can turn it on/),
    ).toBeTruthy();
  });

  it("says_that_nobody_was_found_yet", async () => {
    open("/people", {
      other: server({ people: () => json({ items: [], next_cursor: null }) }),
    });

    expect(await screen.findByText("No people yet")).toBeTruthy();
  });

  it.each([
    ["guest", "/people"],
    ["guest", pathOf(ANNA)],
  ])("hidden_for_%s_at_%s", async (role, path) => {
    const app = open(path, {
      other: server(),
      session: { kind: "user", role },
    });

    await screen.findByRole("listbox", { name: "Photo timeline" });

    expect(app.ctx.calls.navigate).toEqual([{ path: "/", replace: true }]);
    expect(screen.queryByRole("button", { name: "People" })).toBeNull();
    expect(asked(app, "/api/photos/v1/status")).toEqual([]);
    expect(asked(app, PERSONS)).toEqual([]);
    expect(
      app.requests.filter((request) => request.includes("person=")),
    ).toEqual([]);
  });

  it("offers_another_try_when_the_people_could_not_be_read", async () => {
    let works = false;
    const people = () =>
      works
        ? json({ items: [ANNA], next_cursor: null })
        : problem("Broken", 500);
    open("/people", { other: server({ people }) });
    const retry = await screen.findByRole("button", {
      name: /Try again|Retry/,
    });
    works = true;

    await fireEvent.click(retry);

    expect(await screen.findByRole("button", { name: "Anna" })).toBeTruthy();
  });

  it("gives_the_focus_back_to_the_person_who_was_open", async () => {
    const app = open(pathOf(STRANGER), { other: server() });
    await fireEvent.click(
      await screen.findByRole("button", { name: "Back to People" }),
    );
    expect(app.ctx.calls.navigate).toEqual([
      { path: "/people", replace: false },
    ]);

    await waitFor(() => {
      expect(document.activeElement?.textContent).toContain("Who is this?");
    });
  });

  it("notices_that_faces_were_turned_on_meanwhile", async () => {
    let on = false;
    const other: NonNullable<Options["other"]> = (url, init) =>
      server({ faces: on })(url, init);
    const app = open("/", { other });
    await waitFor(() => {
      expect(asked(app, "/api/photos/v1/status")).toHaveLength(1);
    });
    on = true;

    app.ctx.navigate("/people");

    expect(await screen.findByRole("button", { name: "Anna" })).toBeTruthy();
    expect(screen.queryByText("Face recognition is off")).toBeNull();
  });

  it("does_not_say_that_nobody_was_found_before_it_knows_whether_faces_are_on", async () => {
    const waiting: ((response: Response) => void)[] = [];
    const nobody = server({
      people: () => json({ items: [], next_cursor: null }),
    });
    const other: NonNullable<Options["other"]> = (url, init) =>
      url.pathname === "/api/photos/v1/status"
        ? new Promise<Response>((resolve) => {
            waiting.push(resolve);
          })
        : nobody(url, init);
    const app = open("/people", { other });
    await waitFor(() => {
      expect(asked(app, PERSONS).length).toBeGreaterThan(0);
      expect(waiting.length).toBeGreaterThan(0);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(screen.queryByText("No people yet")).toBeNull();

    for (const answer of waiting) answer(status(false));
    expect(await screen.findByText("Face recognition is off")).toBeTruthy();
  });

  it("speaks_german", async () => {
    open("/people", { other: server(), texts: de });

    expect(
      await screen.findByRole("heading", { name: "Personen" }),
    ).toBeTruthy();
    expect(
      await screen.findByRole("button", { name: "Wer ist das?" }),
    ).toBeTruthy();
  });
});

describe("The photos of a person", () => {
  it("asks_for_the_photos_of_this_person_only", async () => {
    const app = open(pathOf(ANNA), { other: server() });

    expect(
      await screen.findByRole("heading", { name: "Anna", level: 1 }),
    ).toBeTruthy();
    await screen.findByRole("option");

    const timeline = asked(app, "/api/photos/v1/timeline/");
    expect(timeline.length).toBeGreaterThan(1);
    for (const request of timeline) {
      const { searchParams } = new URL(request, "http://stube.test");
      expect(searchParams.get("person")).toBe(ANNA.id);
      // The server refuses a view together with a person.
      expect(searchParams.has("view")).toBe(false);
    }
  });

  it("goes_from_one_person_to_another_and_to_all_photos", async () => {
    const timeline = (url: URL) => {
      if (!url.pathname.endsWith("/2026-07")) return undefined;
      const who = url.searchParams.get("person");
      return json({
        items: [photo(who === ANNA.id ? 11 : who === STRANGER.id ? 12 : 13)],
      });
    };
    const app = open(pathOf(ANNA), { other: server(), timeline });
    const shown = (n: number) =>
      waitFor(() => {
        expect(
          app.element.querySelector("[role=option] img")?.getAttribute("src"),
        ).toContain(uuid(n));
      });
    await shown(11);

    app.ctx.navigate(pathOf(STRANGER));
    await shown(12);
    expect(
      await screen.findByRole("heading", { name: "Who is this?", level: 1 }),
    ).toBeTruthy();

    await fireEvent.click(
      within(await sections()).getByRole("button", { name: "Timeline" }),
    );
    await shown(13);
    expect(app.ctx.calls.navigate.at(-1)).toEqual({
      path: "/",
      replace: false,
    });
  });

  it("says_that_a_person_is_gone", async () => {
    const gone = () => problem("Not found", 404, "urn:stube:problem:not-found");
    open(pathOf(ANNA), { other: server({ one: gone }), timeline: gone });

    expect(await screen.findByText("This person isn't here")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
    expect(
      await screen.findByRole("button", { name: "Back to People" }),
    ).toBeTruthy();
  });

  it("shows_no_photos_for_an_address_of_nobody", async () => {
    const app = open("/person/garbage", { other: server() });

    expect(await screen.findByText("This person isn't here")).toBeTruthy();
    await fireEvent.click(
      await screen.findByRole("button", { name: "Back to People" }),
    );
    expect(app.ctx.calls.navigate).toEqual([
      { path: "/people", replace: false },
    ]);
    expect(asked(app, "/api/photos/v1/timeline/")).toEqual([]);
  });

  it("takes_everything_off_the_screen_when_the_person_goes_meanwhile", async () => {
    let gone = false;
    const missing = () =>
      problem("Not found", 404, "urn:stube:problem:not-found");
    const app = open(pathOf(ANNA), {
      other: server({ one: () => (gone ? missing() : json(ANNA)) }),
      timeline: () => (gone ? missing() : undefined),
    });
    await screen.findByRole("heading", { name: "Anna", level: 1 });
    await screen.findByRole("option");
    gone = true;

    document.dispatchEvent(new Event("visibilitychange"));

    expect(await screen.findByText("This person isn't here")).toBeTruthy();
    expect(screen.queryByRole("option")).toBeNull();
    expect(screen.queryByText("Anna")).toBeNull();
    expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
    expect(app.ctx.calls.navigate).toEqual([]);
  });

  it("reads_a_person_again_who_is_opened_again", async () => {
    let now = ANNA;
    const app = open(pathOf(ANNA), { other: server({ one: () => json(now) }) });
    await screen.findByRole("heading", { name: "Anna", level: 1 });
    now = person(1, "Annika", 2);

    app.ctx.navigate("/people");
    await fireEvent.click(await screen.findByRole("button", { name: "Anna" }));

    const title = await screen.findByRole("heading", {
      name: "Annika",
      level: 1,
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(title);
    });
  });
});

describe("Naming a person", () => {
  interface Sent {
    readonly body: unknown;
    readonly match: string | null;
    readonly key: string | null;
  }
  /** Opens the page of the stranger and its dialog; `answer` is what a save gets. */
  async function naming(
    answer: (count: number) => Response | undefined,
    now = () => STRANGER,
    read?: () => Response | undefined,
  ) {
    const sent: Sent[] = [];
    const one = (init?: RequestInit) => {
      if (init?.method !== "PATCH") return read?.() ?? json(now());
      const headers = new Headers(init.headers);
      const body = JSON.parse(init.body as string) as { name: string | null };
      sent.push({
        body,
        match: headers.get("if-match"),
        key: headers.get("idempotency-key"),
      });
      return (
        answer(sent.length) ??
        json({ ...now(), name: body.name, revision: now().revision + 1 })
      );
    };
    open(pathOf(STRANGER), { other: server({ one }) });
    await fireEvent.click(
      await screen.findByRole("button", { name: "Add name" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Add name" });
    const save = async (name: string) => {
      await fireEvent.input(within(dialog).getByLabelText("Name"), {
        target: { value: name },
      });
      await fireEvent.click(
        within(dialog).getByRole("button", { name: "Save" }),
      );
    };
    return { sent, dialog, save };
  }

  it("names_somebody_and_shows_the_name", async () => {
    const { sent, save, dialog } = await naming(() => undefined);
    expect(
      within(dialog).getByText(
        /Everyone in the household who sees a photo of this person/,
      ),
    ).toBeTruthy();

    await save("  Ben ");

    expect(
      await screen.findByRole("heading", { name: "Ben", level: 1 }),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Rename" })).toBeTruthy();
    expect(sent).toMatchObject([{ body: { name: "Ben" }, match: '"1"' }]);
  });

  it.each([
    ["", "Enter a name"],
    ["x".repeat(101), "Use at most 100 characters"],
  ])("refuses_%s", async (name, why) => {
    const { sent, save, dialog } = await naming(() => undefined);

    await save(name);

    expect(await within(dialog).findByText(why)).toBeTruthy();
    expect(sent).toEqual([]);
  });

  it("sends_the_same_request_again_after_a_lost_answer", async () => {
    const { sent, save, dialog } = await naming((count) =>
      count === 1 ? problem("Broken", 500) : undefined,
    );
    await save("Ben");
    expect(
      await within(dialog).findByText(
        "The name could not be saved. Try again.",
      ),
    ).toBeTruthy();

    await save("Ben");

    expect(
      await screen.findByRole("heading", { name: "Ben", level: 1 }),
    ).toBeTruthy();
    expect(sent[1]).toEqual(sent[0]);
    expect(sent[0]?.key).toBeTruthy();
  });

  it("says_that_somebody_was_faster_and_saves_over_it_when_asked_again", async () => {
    let now = STRANGER;
    const { sent, save, dialog } = await naming(
      (count) => {
        if (count > 1) return undefined;
        now = person(2, "Benjamin", 5);
        return problem("Changed", 412, "urn:stube:problem:precondition-failed");
      },
      () => now,
    );
    await save("Ben");
    expect(
      await within(dialog).findByText(
        /Somebody changed this person in the meantime/,
      ),
    ).toBeTruthy();

    await save("Ben");

    expect(
      await screen.findByRole("heading", { name: "Ben", level: 1 }),
    ).toBeTruthy();
    expect(sent.map(({ match }) => match)).toEqual(['"1"', '"5"']);
  });

  it("sends_a_name_typed_back_after_a_lost_answer", async () => {
    let now = person(2, "Ben");
    const sent: unknown[] = [];
    const one = (init?: RequestInit) => {
      if (init?.method !== "PATCH") return json(now);
      const { name } = JSON.parse(init.body as string) as { name: string };
      sent.push([name, new Headers(init.headers).get("if-match")]);
      if (sent.length === 1) {
        now = person(2, name, 2);
        return problem("Broken", 500);
      }
      if (sent.length === 2)
        return problem("Changed", 412, "urn:stube:problem:precondition-failed");
      return json(person(2, name, 3));
    };
    open(pathOf(STRANGER), { other: server({ one }) });
    await fireEvent.click(
      await screen.findByRole("button", { name: "Rename" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "Rename" });
    const save = async (name: string) => {
      await fireEvent.input(within(dialog).getByLabelText("Name"), {
        target: { value: name },
      });
      await fireEvent.click(
        within(dialog).getByRole("button", { name: "Save" }),
      );
    };
    await save("Bob");
    await within(dialog).findByText("The name could not be saved. Try again.");

    await save("Ben");
    expect(
      await within(dialog).findByText(/who is now called Bob/),
    ).toBeTruthy();
    await save("Ben");

    await waitFor(() => {
      expect(sent).toEqual([
        ["Bob", '"1"'],
        ["Ben", '"1"'],
        ["Ben", '"2"'],
      ]);
    });
    expect(
      await screen.findByRole("heading", { name: "Ben", level: 1 }),
    ).toBeTruthy();
  });

  it("takes_a_name_back_after_a_lost_answer", async () => {
    const { sent, save, dialog } = await naming(
      (count) => (count === 1 ? problem("Broken", 500) : undefined),
      () => STRANGER,
    );
    await save("Bob");
    await within(dialog).findByText("The name could not be saved. Try again.");

    await save("");

    await waitFor(() => {
      expect(sent).toHaveLength(2);
    });
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
  });

  it("closes_when_the_person_has_that_name_already", async () => {
    let now = STRANGER;
    const { sent, save } = await naming(
      () => {
        now = person(2, "Ben", 5);
        return problem("Changed", 412, "urn:stube:problem:precondition-failed");
      },
      () => now,
    );
    await save("Ben");

    expect(
      await screen.findByRole("heading", { name: "Ben", level: 1 }),
    ).toBeTruthy();
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(sent).toHaveLength(1);
  });

  it("keeps_what_was_typed_when_the_person_cannot_be_read_again", async () => {
    let broken = false;
    const { save, dialog } = await naming(
      () => {
        broken = true;
        return problem("Changed", 412, "urn:stube:problem:precondition-failed");
      },
      () => STRANGER,
      () => (broken ? problem("Broken", 500) : undefined),
    );

    await save("Ben");

    expect(
      await within(dialog).findByText(
        "The name could not be saved. Try again.",
      ),
    ).toBeTruthy();
    expect(within(dialog).getByLabelText<HTMLInputElement>("Name").value).toBe(
      "Ben",
    );
  });

  it("is_held_against_the_person_that_the_form_showed", async () => {
    const sent: (string | null)[] = [];
    let held: ((response: Response) => void) | undefined;
    let slow = false;
    const normal = server({
      one: (init) => {
        if (init?.method !== "PATCH") return json(STRANGER);
        sent.push(new Headers(init.headers).get("if-match"));
        return json(person(2, "Ben", 3));
      },
    });
    const other: NonNullable<Options["other"]> = (url, init) =>
      slow && url.pathname.startsWith(`${PERSONS}/`) && init?.method !== "PATCH"
        ? new Promise<Response>((resolve) => {
            held = resolve;
          })
        : normal(url, init);
    open(pathOf(STRANGER), { other });
    const add = await screen.findByRole("button", { name: "Add name" });
    slow = true;
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => {
      expect(held).toBeTruthy();
    });

    await fireEvent.click(add);
    held?.(json(person(2, "Benjamin", 2)));
    await new Promise((resolve) => setTimeout(resolve, 20));
    const dialog = await screen.findByRole("dialog", { name: "Add name" });
    await fireEvent.input(within(dialog).getByLabelText("Name"), {
      target: { value: "Ben" },
    });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));

    await waitFor(() => {
      expect(sent).toEqual(['"1"']);
    });
  });

  it("says_that_a_name_cannot_be_used", async () => {
    const { save, dialog } = await naming(() =>
      problem("Invalid", 400, "urn:stube:problem:validation-failed"),
    );

    await save("B\u0000n");

    expect(
      await within(dialog).findByText(
        "This name cannot be used. Try another one.",
      ),
    ).toBeTruthy();
  });
});

describe("Correcting a person", () => {
  /** Anna's page with two photos, of which the second one is chosen for "Not this person". */
  async function takingOff(answer: (count: number) => Response | undefined) {
    const sent: { body: unknown; key: string | null }[] = [];
    let items = [photo(2), photo(1)];
    const base = server();
    const other: NonNullable<Options["other"]> = (url, init) => {
      if (url.pathname === "/api/photos/v1/timeline/buckets")
        return json({
          buckets: [
            {
              key: "2026-07",
              count: items.length,
              etag: `w${String(items.length)}`,
            },
          ],
        });
      if (url.pathname.startsWith("/api/photos/v1/timeline/buckets/"))
        return json({ items });
      if (!url.pathname.endsWith("/assets/remove")) return base(url, init);
      expect(url.pathname).toBe(`${PERSONS}/${uuid(1)}/assets/remove`);
      sent.push({
        body: JSON.parse(init?.body as string),
        key: new Headers(init?.headers).get("idempotency-key"),
      });
      const refused = answer(sent.length);
      if (refused) return refused;
      items = items.filter(({ id }) => id !== asset(1));
      return json({ assets: [asset(1)] });
    };
    const app = open(pathOf(ANNA), { other });
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(2);
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: "Select" }),
    );
    const last = screen.getAllByRole("option")[1];
    if (last) await fireEvent.click(last);
    await fireEvent.click(
      await screen.findByRole("button", { name: "Not this person" }),
    );
    const question = await screen.findByRole("dialog", {
      name: "Is this somebody else?",
    });
    return { app, sent, question };
  }

  it("takes_photos_of_somebody_else_off_the_page", async () => {
    const { app, sent, question } = await takingOff(() => undefined);
    expect(question.textContent).toContain("everyone in the household");
    expect(sent).toEqual([]);

    await fireEvent.click(
      within(question).getByRole("button", { name: "Take off this page" }),
    );

    await waitFor(() => {
      expect(app.ctx.calls.toast.map(({ message }) => message)).toEqual([
        "1 photo taken off this person",
      ]);
    });
    expect(sent).toMatchObject([{ body: { assets: [asset(1)] } }]);
    await waitFor(() => {
      expect(screen.getAllByRole("option")).toHaveLength(1);
    });
    expect(screen.queryByRole("toolbar", { name: "Selection" })).toBeNull();
  });

  it("sends_the_same_correction_again_after_a_lost_answer", async () => {
    const { app, sent, question } = await takingOff((count) =>
      count === 1 ? problem("Broken", 500) : undefined,
    );
    await fireEvent.click(
      within(question).getByRole("button", { name: "Take off this page" }),
    );
    expect(
      await within(question).findByText("That did not work. Try again."),
    ).toBeTruthy();
    expect(app.ctx.calls.toast).toEqual([]);

    await fireEvent.click(
      within(question).getByRole("button", { name: "Try again" }),
    );

    await waitFor(() => {
      expect(app.ctx.calls.toast).toHaveLength(1);
    });
    expect(sent[0]?.key).toBeTruthy();
    expect(sent[1]).toEqual(sent[0]);
  });

  it("does_not_say_that_photos_are_gone_when_the_person_is", async () => {
    const { app, question } = await takingOff(() => problem("Not found", 404));
    await fireEvent.click(
      within(question).getByRole("button", { name: "Take off this page" }),
    );

    expect(
      await within(question).findByText("This person isn't here any more."),
    ).toBeTruthy();
    expect(app.ctx.calls.toast).toEqual([]);
  });

  it("offers_that_on_the_page_of_a_person_only", async () => {
    open("/", { other: server() });
    const tile = await screen.findByRole("option");
    await fireEvent.click(
      await screen.findByRole("button", { name: "Select" }),
    );
    await fireEvent.click(tile);

    expect(
      await screen.findByRole("button", { name: "Add to album" }),
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: "Not this person" }),
    ).toBeNull();
  });

  /** Opens the page of the stranger and chooses Anna as the same person. */
  async function merging(answer: (count: number) => Response | undefined) {
    const sent: { body: unknown; key: string | null }[] = [];
    const base = server();
    const other: NonNullable<Options["other"]> = (url, init) => {
      if (!url.pathname.endsWith("/merge")) return base(url, init);
      expect(url.pathname).toBe(`${PERSONS}/${uuid(2)}/merge`);
      sent.push({
        body: JSON.parse(init?.body as string),
        key: new Headers(init?.headers).get("idempotency-key"),
      });
      return (
        answer(sent.length) ?? json({ ...STRANGER, name: "Anna", revision: 2 })
      );
    };
    open(pathOf(STRANGER), { other });
    await fireEvent.click(
      await screen.findByRole("button", { name: "More actions" }),
    );
    await fireEvent.click(
      await screen.findByRole("menuitem", {
        name: "Same person as…",
        hidden: true,
      }),
    );
    const choice = await screen.findByRole("dialog", {
      name: "Who is the same person?",
    });
    expect(
      within(choice).queryByRole("button", { name: "Who is this?" }),
    ).toBeNull();
    await fireEvent.click(
      await within(choice).findByRole("button", { name: "Anna" }),
    );
    const question = await screen.findByRole("dialog", {
      name: "Are they the same person?",
    });
    return { sent, question };
  }

  it("makes_one_person_of_two_after_a_question", async () => {
    const { sent, question } = await merging(() => undefined);
    expect(question.textContent).toContain(
      "as Anna, for everyone in the household. This cannot be undone.",
    );
    expect(sent).toEqual([]);

    await fireEvent.click(
      within(question).getByRole("button", { name: "Make one person" }),
    );

    expect(
      await screen.findByRole("heading", { name: "Anna", level: 1 }),
    ).toBeTruthy();
    expect(sent).toMatchObject([{ body: { sources: [ANNA.id] } }]);
  });

  it("sends_the_same_merge_again_after_a_lost_answer", async () => {
    const { sent, question } = await merging((count) =>
      count === 1 ? problem("Broken", 500) : undefined,
    );
    const confirm = within(question).getByRole("button", {
      name: "Make one person",
    });
    await fireEvent.click(confirm);
    expect(
      await within(question).findByText("That did not work. Try again."),
    ).toBeTruthy();

    await fireEvent.click(confirm);

    expect(
      await screen.findByRole("heading", { name: "Anna", level: 1 }),
    ).toBeTruthy();
    expect(sent[0]?.key).toBeTruthy();
    expect(sent[1]).toEqual(sent[0]);
  });

  it("sends_it_again_also_after_going_back", async () => {
    const { sent, question } = await merging((count) =>
      count === 1 ? problem("Broken", 500) : undefined,
    );
    await fireEvent.click(
      within(question).getByRole("button", { name: "Make one person" }),
    );
    await within(question).findByText("That did not work. Try again.");
    await fireEvent.click(
      within(question).getByRole("button", { name: "Back" }),
    );
    await fireEvent.click(await screen.findByRole("button", { name: "Anna" }));
    await fireEvent.click(
      await screen.findByRole("button", { name: "Make one person" }),
    );

    expect(
      await screen.findByRole("heading", { name: "Anna", level: 1 }),
    ).toBeTruthy();
    expect(sent[1]).toEqual(sent[0]);
  });

  it("says_which_name_goes_away", () => {
    expect(peopleEn.same.detail("Anna", "Ann")).toContain("as Anna");
    expect(peopleEn.same.detail("Anna", "Ann")).toContain(
      "The name Ann goes away.",
    );
    expect(peopleEn.same.detail("Anna", "Anna")).not.toContain("goes away");
    expect(peopleEn.same.detail(null, null)).toContain("on one page");
  });
});

describe("Hiding a person", () => {
  const menu = async (name: string) => {
    await fireEvent.click(
      await screen.findByRole("button", { name: "More actions" }),
    );
    await fireEvent.click(
      await screen.findByRole("menuitem", { name, hidden: true }),
    );
  };

  /** A household with Anna and somebody unknown; `answer` is what a change gets. */
  function household(
    answer: (count: number) => Response | undefined = () => undefined,
    first = ANNA,
  ) {
    let anna = first;
    const sent: { body: unknown; match: string | null; key: string | null }[] =
      [];
    const other = server({
      people: (url) =>
        json({
          items: [anna, STRANGER].filter(
            (one) =>
              !one.hidden || url.searchParams.get("include_hidden") === "true",
          ),
          next_cursor: null,
        }),
      one: (init) => {
        if (init?.method !== "PATCH") return json(anna);
        const headers = new Headers(init.headers);
        const body = JSON.parse(init.body as string) as { hidden: boolean };
        sent.push({
          body,
          match: headers.get("if-match"),
          key: headers.get("idempotency-key"),
        });
        const refused = answer(sent.length);
        // Somebody else was faster.
        if (refused?.status === 412) anna = { ...anna, revision: 5 };
        if (!refused) anna = { ...anna, ...body, revision: anna.revision + 1 };
        return refused ?? json(anna);
      },
    });
    return { other, sent };
  }

  it("hidden_people_are_left_out_until_asked_for", async () => {
    const { other, sent } = household();
    open(pathOf(ANNA), { other });
    await menu("Hide person");
    const question = await screen.findByRole("dialog", {
      name: "Hide this person?",
    });
    expect(question.textContent).toContain("for everyone in the household");
    expect(sent).toEqual([]);

    await fireEvent.click(
      within(question).getByRole("button", { name: "Hide" }),
    );
    expect(
      await screen.findByRole("button", { name: "Who is this?" }),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Anna/ })).toBeNull();
    expect(sent).toMatchObject([{ body: { hidden: true }, match: '"1"' }]);

    await menu("Show hidden people");
    await fireEvent.click(
      await screen.findByRole("button", { name: "Anna Hidden" }),
    );
    await menu("Show in People again");
    await fireEvent.click(
      await screen.findByRole("button", { name: "Show again" }),
    );
    await waitFor(() => {
      expect(sent[1]).toMatchObject({ body: { hidden: false }, match: '"2"' });
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Back to People" }),
    );
    expect(await screen.findByRole("button", { name: "Anna" })).toBeTruthy();
  });

  it("leaves_hidden_people_out_again", async () => {
    open("/people", {
      other: household(() => undefined, { ...ANNA, hidden: true }).other,
    });
    await screen.findByRole("button", { name: "Who is this?" });
    expect(screen.queryByRole("button", { name: /Anna/ })).toBeNull();
    await menu("Show hidden people");
    await screen.findByRole("button", { name: "Anna Hidden" });

    await menu("Leave out hidden people");

    await waitFor(() => {
      expect(screen.queryByRole("button", { name: /Anna/ })).toBeNull();
      expect(screen.getByRole("button", { name: "Who is this?" })).toBeTruthy();
    });
  });

  it("asks_for_hidden_people_on_further_pages_too", async () => {
    const people = (url: URL) =>
      json(
        url.searchParams.get("cursor")
          ? { items: [STRANGER], next_cursor: null }
          : { items: [ANNA], next_cursor: "two" },
      );
    const app = open("/people", { other: server({ people }) });
    await screen.findByRole("button", { name: "Anna" });
    await menu("Show hidden people");
    await waitFor(() => {
      expect(asked(app, `${PERSONS}?include_hidden=true`)).toHaveLength(1);
      nearEnd();
    });
    await screen.findByRole("button", { name: "Who is this?" });

    const further = asked(app, PERSONS).filter((request) =>
      request.includes("cursor="),
    );
    expect(further.at(-1)).toContain("include_hidden=true");
  });

  it("says_that_everybody_is_hidden", async () => {
    const people = (url: URL) =>
      json({
        items:
          url.searchParams.get("include_hidden") === "true"
            ? [{ ...ANNA, hidden: true }]
            : [],
        next_cursor: null,
      });
    open("/people", { other: server({ people }) });
    expect(await screen.findByText("Everybody is hidden")).toBeTruthy();
    expect(screen.queryByText("No people yet")).toBeNull();

    await fireEvent.click(
      screen.getByRole("button", { name: "Show hidden people" }),
    );

    expect(
      await screen.findByRole("button", { name: "Anna Hidden" }),
    ).toBeTruthy();
  });

  it("says_that_nobody_is_hidden", async () => {
    const app = open("/people", { other: server() });
    await screen.findByRole("button", { name: "Anna" });
    await menu("Show hidden people");
    await waitFor(() => {
      expect(app.ctx.calls.toast.map(({ message }) => message)).toEqual([
        "Nobody is hidden",
      ]);
    });
  });

  it("does_not_join_somebody_with_a_hidden_person", async () => {
    open(pathOf(ANNA), {
      other: household(() => undefined, { ...ANNA, hidden: true }).other,
    });
    await fireEvent.click(
      await screen.findByRole("button", { name: "More actions" }),
    );
    expect(
      await screen.findByRole("menuitem", {
        name: "Show in People again",
        hidden: true,
      }),
    ).toBeTruthy();
    expect(
      screen.queryByRole("menuitem", { name: "Same person as…", hidden: true }),
    ).toBeNull();
  });

  it("offers_no_further_try_when_the_person_is_gone", async () => {
    open(pathOf(ANNA), { other: household(() => problem("Gone", 404)).other });
    await menu("Hide person");
    await fireEvent.click(await screen.findByRole("button", { name: "Hide" }));
    const question = screen.getByRole("dialog", { name: "Hide this person?" });
    expect(
      await within(question).findByText("This person isn't here any more."),
    ).toBeTruthy();
    expect(
      within(question)
        .getAllByRole("button")
        .map((button) => button.textContent.trim()),
    ).toEqual(["Close"]);
  });

  it("hides_somebody_with_the_same_request_after_a_lost_answer", async () => {
    const { other, sent } = household((count) =>
      count === 1 ? problem("Broken", 500) : undefined,
    );
    open(pathOf(ANNA), { other });
    await menu("Hide person");
    await fireEvent.click(await screen.findByRole("button", { name: "Hide" }));
    await screen.findByText("That did not work. Try again.");

    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));

    expect(
      await screen.findByRole("button", { name: "Who is this?" }),
    ).toBeTruthy();
    expect(sent[0]?.key).toBeTruthy();
    expect(sent[1]).toEqual(sent[0]);
  });

  it("hides_somebody_whom_another_member_changed_meanwhile", async () => {
    const { other, sent } = household((count) =>
      count === 1
        ? problem("Changed", 412, "urn:stube:problem:precondition-failed")
        : undefined,
    );
    open(pathOf(ANNA), { other });
    await menu("Hide person");
    await fireEvent.click(await screen.findByRole("button", { name: "Hide" }));
    await screen.findByText("That did not work. Try again.");
    await fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(
      await screen.findByRole("button", { name: "Who is this?" }),
    ).toBeTruthy();
    expect(sent[1]?.key).not.toBe(sent[0]?.key);
    expect(sent.map(({ match }) => match)).toEqual(['"1"', '"5"']);
  });
});
