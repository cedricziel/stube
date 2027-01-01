import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  asset,
  json,
  open,
  photo,
  problem,
  type Options,
} from "./albums-helpers.ts";
import { de } from "../src/texts/de.ts";

beforeAll(polyfillDialog);

const uuid = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const personId = (n: number) => `stube:photos:person:${uuid(n)}`;
const faceId = (n: number) => `stube:photos:face:${uuid(n)}`;
const face = (n: number, person: [number, string | null] | null) => ({
  id: faceId(n),
  box: { x: 0.1 * n, y: 0.2, width: 0.1, height: 0.2 },
  person: person ? { id: personId(person[0]), name: person[1] } : null,
});
const person = (n: number, name: string | null, hidden = false) => ({
  id: personId(n),
  name,
  hidden,
  revision: 7,
  cover: {
    face: faceId(n + 100),
    asset: asset(1),
    box: { x: 0, y: 0, width: 1, height: 1 },
  },
});
/** Anna, somebody found without a name, and a face that is nobody's yet. */
const THREE = [face(1, [1, "Anna"]), face(2, [2, null]), face(3, null)];
const KNOWN = [person(1, "Anna"), person(2, null), person(3, "Ben")];

interface Sent {
  readonly call: string;
  readonly body: unknown;
  readonly key: string | null;
}
interface Server {
  on?: boolean;
  faces?: readonly unknown[];
  people?: readonly ReturnType<typeof person>[];
  write?: (sent: Sent, count: number) => Response | Promise<Response>;
}
function library(server: Server = {}, options: Options = {}, path = "/") {
  const { on = true, people = KNOWN, write } = server;
  const sent: Sent[] = [];
  const app = open(path, {
    ...options,
    other: (url, init) => {
      const { pathname } = url;
      const method = init?.method ?? "GET";
      if (pathname === "/api/photos/v1/status")
        return json({
          intelligence: {
            semantic: { enabled: false, reading: false },
            faces: { enabled: on },
          },
        });
      if (pathname.endsWith(`/assets/${uuid(1)}`))
        return json({
          ...photo(1),
          width: 320,
          height: 240,
          file_name: "IMG_1.JPG",
          media_type: "image/jpeg",
          size: 1000,
          revision: 1,
          state: "ready",
          camera: {},
          sources: {},
        });
      if (pathname.endsWith(`/assets/${uuid(1)}/faces`))
        return json({ items: server.faces ?? THREE });
      if (method !== "GET" && /\/(faces|persons)\//.test(pathname)) {
        const one: Sent = {
          call: `${method} ${pathname.replace("/api/photos/v1", "")}`,
          body: JSON.parse(typeof init?.body === "string" ? init.body : "null"),
          key: new Headers(init?.headers).get("idempotency-key"),
        };
        sent.push(one);
        return write?.(one, sent.length) ?? json(person(2, "Lena"));
      }
      if (pathname === "/api/photos/v1/persons") {
        const q = url.searchParams.get("q")?.toLowerCase() ?? "";
        return json({
          items: people.filter(
            ({ name, hidden }) =>
              (q === "" || name?.toLowerCase().startsWith(q)) &&
              (!hidden || url.searchParams.has("include_hidden")),
          ),
          next_cursor: null,
        });
      }
      if (pathname.startsWith("/api/photos/v1/persons/"))
        return json(people.find(({ id }) => id.endsWith(pathname.slice(-36))));
      return undefined;
    },
  });
  return { ...app, sent };
}
async function openPhoto() {
  const tile = await screen.findByRole("option");
  await fireEvent.click(tile);
  return screen.findByRole("dialog");
}
/** Opens the photo and its details, where the people are listed. */
async function openDetails(heading = "In this photo", info = "Info") {
  const viewer = await openPhoto();
  await fireEvent.click(within(viewer).getByRole("button", { name: info }));
  return within(viewer).findByRole("region", { name: heading });
}
const read = (app: ReturnType<typeof library>) =>
  app.requests.filter((request) => request.endsWith("/faces"));
const who = (name: string) => screen.findByRole("dialog", { name });
async function typeName(dialog: HTMLElement, name: string) {
  await fireEvent.input(within(dialog).getByLabelText("Name"), {
    target: { value: name },
  });
}
const save = (dialog: HTMLElement, name = "Save") =>
  fireEvent.click(within(dialog).getByRole("button", { name }));

describe("Faces in the viewer", () => {
  it("lists_who_is_in_the_photo_and_how_many_have_no_name", async () => {
    library();
    const list = await openDetails();

    expect(
      within(list)
        .getAllByRole("button")
        .map((row) => row.textContent.trim()),
    ).toEqual(["Anna", "Who is this?", "Who is this?"]);
    expect(
      within(list).getByRole("button", {
        name: "Who is this? Face 3 from the left",
      }),
    ).toBeTruthy();
    expect(within(list).getByText("2 faces have no name")).toBeTruthy();
    expect(await axeViolations(list)).toEqual([]);
  });

  it("the_button_shows_every_frame_and_the_keyboard_reaches_them", async () => {
    library();
    const viewer = await openPhoto();
    const button = await within(viewer).findByRole("button", {
      name: "Show faces",
    });
    const frames = () => [
      ...viewer.querySelectorAll<HTMLElement>("[data-face]"),
    ];
    expect(frames().map((frame) => frame.tabIndex)).toEqual([-1, -1, -1]);
    expect(frames()[1]?.textContent.trim()).toBe("Who is this?");

    await fireEvent.click(button);

    expect(button.getAttribute("aria-pressed")).toBe("true");
    expect(frames().map((frame) => frame.tabIndex)).toEqual([0, 0, 0]);
    // Many long questions would cover the faces beside them.
    expect(frames().map((frame) => frame.textContent.trim())).toEqual([
      "Anna",
      "?",
      "?",
    ]);
    expect(frames()[1]?.getAttribute("aria-label")).toContain("Who is this?");
  });

  it("opens_the_photos_of_somebody", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: "Anna" }),
    );
    await save(await who("Anna"), "Show photos");

    expect(app.ctx.calls.navigate).toEqual([
      {
        path: `/person/${encodeURIComponent(personId(1))}`,
        replace: false,
      },
    ]);
  });

  it("opens_the_photos_of_somebody_from_a_photo_opened_by_its_link", async () => {
    const app = library({}, {}, `/asset/${encodeURIComponent(asset(1))}`);
    await fireEvent.click(await screen.findByRole("button", { name: "Info" }));
    const list = await screen.findByRole("region", { name: "In this photo" });
    await fireEvent.click(within(list).getByRole("button", { name: "Anna" }));
    await save(await who("Anna"), "Show photos");

    const path = `/person/${encodeURIComponent(personId(1))}`;
    await new Promise((done) => setTimeout(done, 50));
    expect(app.ctx.calls.navigate).toEqual([{ path, replace: false }]);
  });

  it("names_somebody_found_in_other_photos_too", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 2/ }),
    );
    const dialog = await who("Who is this?");
    expect(within(dialog).getByText(/^All photos that Stube/)).toBeTruthy();
    await typeName(dialog, " Lena ");
    await save(dialog);

    expect(await screen.findByText("Saved as Lena")).toBeTruthy();
    expect(app.sent).toMatchObject([
      { call: `PATCH /persons/${uuid(2)}`, body: { name: "Lena" } },
    ]);
    await waitFor(() => {
      expect(read(app)).toHaveLength(2);
    });
  });

  it("names_a_face_that_is_nobodys_yet", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 3/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "Lena");
    await save(dialog);

    await screen.findByText("Saved as Lena");
    expect(app.sent).toMatchObject([
      {
        call: `PUT /faces/${uuid(3)}/person`,
        body: { person: null, name: "Lena" },
      },
    ]);
  });

  it("offers_somebody_who_has_the_name_before_adding_a_second_one", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 3/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "ben");
    await save(dialog);

    expect(
      await within(dialog).findByText(/There is already somebody called ben/),
    ).toBeTruthy();
    expect(app.sent).toEqual([]);
    await fireEvent.click(within(dialog).getByRole("button", { name: "Ben" }));
    await save(dialog);

    await screen.findByText("Saved as Ben");
    expect(app.sent).toMatchObject([
      {
        call: `PUT /faces/${uuid(3)}/person`,
        body: { person: personId(3) },
      },
    ]);
  });

  it("adds_a_second_one_with_the_name_when_saved_again", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 3/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "Ben");
    await save(dialog);
    await within(dialog).findByText(/There is already somebody called Ben/);
    await save(dialog);

    await screen.findByText("Saved as Ben");
    expect(app.sent[0]?.body).toEqual({ person: null, name: "Ben" });
  });

  it("gives_all_photos_of_somebody_to_the_one_chosen", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 2/ }),
    );
    const dialog = await who("Who is this?");
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Anna" }),
    );
    await save(dialog);
    let question = await who("Are they the same person?");
    expect(within(question).getByRole("alert").textContent).toMatch(
      /Anna.*This cannot be undone/,
    );
    expect(app.sent).toEqual([]);
    await save(question, "Back");
    await save(await who("Who is this?"));
    question = await who("Are they the same person?");
    await save(question, "Make one person");

    await screen.findByText("Saved as Anna");
    expect(app.sent).toMatchObject([
      {
        call: `POST /persons/${uuid(1)}/merge`,
        body: { sources: [personId(2)] },
      },
    ]);
  });

  it("looks_again_before_another_answer_than_the_one_that_failed", async () => {
    const people = [...KNOWN];
    const app = library({
      people,
      write: () => {
        people[1] = person(2, "Clara");
        return Promise.reject(new TypeError("offline"));
      },
    });
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 2/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "Lena");
    await save(dialog);
    await within(dialog).findByText("That did not work. Try again.");
    await typeName(dialog, "An");
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Anna" }),
    );
    await save(dialog);
    await save(await who("Are they the same person?"), "Make one person");

    await screen.findByText(/This has changed in the meantime/);
    expect(app.sent).toHaveLength(1);
  });

  it("says_that_the_names_may_be_old_when_reading_them_again_fails", async () => {
    const faces = [...THREE];
    let fails = false;
    library({
      get faces() {
        if (fails) throw new TypeError("offline");
        return faces;
      },
      write: () => {
        fails = true;
        return json(person(2, "Lena"));
      },
    });
    const list = await openDetails();
    await fireEvent.click(within(list).getByRole("button", { name: /Face 2/ }));
    const dialog = await who("Who is this?");
    await typeName(dialog, "Lena");
    await save(dialog);

    expect(
      await screen.findByText("The people in this photo could not be loaded."),
    ).toBeTruthy();
    expect(within(list).getByRole("button", { name: "Anna" })).toBeTruthy();
  });

  it.each(["Lena", "Anna"])(
    "keeps_a_name_given_in_the_meantime_from_%s",
    async (name) => {
      const people = [...KNOWN];
      const app = library({ people });
      await fireEvent.click(
        within(await openDetails()).getByRole("button", { name: /Face 2/ }),
      );
      const dialog = await who("Who is this?");
      if (name === "Anna")
        await fireEvent.click(
          await within(dialog).findByRole("button", { name }),
        );
      else await typeName(dialog, name);
      const before = read(app).length;
      people[1] = person(2, "Clara");
      await save(dialog);
      if (name === "Anna")
        await save(await who("Are they the same person?"), "Make one person");

      await screen.findByText(/This has changed in the meantime/);
      expect(app.sent).toEqual([]);
      await waitFor(() => {
        expect(read(app).length).toBeGreaterThan(before);
      });
    },
  );

  it("joins_two_after_a_lost_answer_without_asking_twice", async () => {
    const app = library({
      write: (_, count) =>
        count === 1
          ? Promise.reject(new TypeError("offline"))
          : json(person(1, "Anna")),
    });
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 2/ }),
    );
    const dialog = await who("Who is this?");
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Anna" }),
    );
    await save(dialog);
    await save(await who("Are they the same person?"), "Make one person");
    await within(dialog).findByText("That did not work. Try again.");
    await save(dialog);

    await screen.findByText("Saved as Anna");
    expect(app.sent).toHaveLength(2);
    expect(app.sent[1]).toEqual(app.sent[0]);
  });

  it("says_that_it_is_somebody_else", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: "Anna" }),
    );
    const dialog = await who("Anna");
    await save(dialog, "Somebody else");
    await fireEvent.click(
      await within(dialog).findByRole("button", { name: "Ben" }),
    );
    expect(within(dialog).queryByRole("button", { name: "Anna" })).toBeNull();
    await save(dialog);

    await screen.findByText("Saved as Ben");
    expect(app.sent).toMatchObject([
      {
        call: `PUT /faces/${uuid(1)}/person`,
        body: { person: personId(3) },
      },
    ]);
  });

  it("takes_a_face_off_somebody_without_knowing_who_it_is", async () => {
    const app = library();
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: "Anna" }),
    );
    const dialog = await who("Anna");
    await save(dialog, "Somebody else");
    await save(dialog, "Not Anna, I don't know who");

    await screen.findByText("No longer shown as Anna");
    expect(app.sent[0]?.body).toEqual({ person: null });
  });

  it("sends_the_same_answer_again_after_a_lost_one", async () => {
    const people = [...KNOWN];
    const app = library({
      people,
      write: (_, count) => {
        if (count > 1) return json(person(2, "Lena"));
        // It was done, and only the answer is lost.
        people.push(person(4, "Lena"));
        return Promise.reject(new TypeError("offline"));
      },
    });
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 3/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "Lena");
    await save(dialog);
    await within(dialog).findByText("That did not work. Try again.");
    await save(dialog);

    await screen.findByText("Saved as Lena");
    expect(app.sent[1]).toEqual(app.sent[0]);
    expect(app.sent[0]?.key).toBeTruthy();
  });

  it("who_may_not_change_people_keeps_the_names_without_the_form", async () => {
    library({
      write: () => problem("Forbidden", 403, "urn:stube:problem:forbidden"),
    });
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: "Anna" }),
    );
    const dialog = await who("Anna");
    await save(dialog, "Somebody else");
    await save(dialog, "Not Anna, I don't know who");

    await within(dialog).findByText(/You can't change people/);
    expect(within(dialog).queryByLabelText("Name")).toBeNull();
    expect(
      within(dialog).getByRole("button", { name: "Show photos" }),
    ).toBeTruthy();
  });

  it("looks_again_when_somebody_was_faster", async () => {
    const app = library({
      write: () => problem("Not found", 404, "urn:stube:problem:not-found"),
    });
    await fireEvent.click(
      within(await openDetails()).getByRole("button", { name: /Face 3/ }),
    );
    const dialog = await who("Who is this?");
    await typeName(dialog, "Lena");
    await save(dialog);

    await within(dialog).findByText(/This has changed in the meantime/);
    await waitFor(() => {
      expect(read(app)).toHaveLength(2);
    });
  });

  it.each([
    ["while_faces_are_off", { on: false }, {}],
    ["for_a_guest", {}, { session: { kind: "user", role: "guest" } as const }],
    ["for_a_link", {}, { session: { kind: "link", role: "guest" } as const }],
  ])("asks_for_no_faces_%s", async (_, server, options) => {
    const app = library(server, options);
    const viewer = await openPhoto();
    await new Promise((resolve) => setTimeout(resolve, 30));

    expect(read(app)).toEqual([]);
    expect(
      within(viewer).queryByRole("button", { name: "Show faces" }),
    ).toBeNull();
  });

  it("speaks_german", async () => {
    library({}, { texts: de });
    const list = await openDetails("Auf diesem Foto", "Fotoinfos");

    expect(
      within(list).getByText("2 Gesichter haben keinen Namen"),
    ).toBeTruthy();
    await fireEvent.click(
      within(list).getByRole("button", { name: /Gesicht 3 von links/ }),
    );
    expect(await who("Wer ist das?")).toBeTruthy();
  });
});
