import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import {
  album,
  json,
  open,
  pageOf,
  problem,
  type Options,
} from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(polyfillDialog);

/** The album as `POST /albums` answers it. */
const created = (n: number, title: string) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title,
  description: "",
  cover: null,
  sort: "manual",
  revision: 1,
  role: "owner",
  created_at: "2026-07-12T10:00:00Z",
  updated_at: "2026-07-12T10:00:00Z",
});
const made = (n: number, title = "Summer") =>
  json(created(n, title), { status: 201 });
const validation = (pointer: string, detail: string) =>
  new Response(
    JSON.stringify({
      type: "urn:stube:problem:validation",
      title: "Validation failed",
      status: 400,
      errors: [{ pointer, detail }],
    }),
    { status: 400, headers: { "content-type": "application/problem+json" } },
  );

/** The albums screen with one album, ready for a new one. */
async function ready(
  create: Options["create"],
  albums: unknown[] = [album(1)],
) {
  const app = open("/albums", { albums: () => pageOf(albums), create });
  await within(
    await screen.findByRole("region", { name: "Albums" }),
  ).findByRole("button", { name: "New album" });
  return app;
}

/** The screen's own button; the sidebar has one of the same name. */
const opener = () =>
  within(screen.getByRole("region", { name: "Albums" })).getByRole("button", {
    name: "New album",
  });
async function openDialog() {
  opener().focus();
  await fireEvent.click(opener());
  return screen.findByRole("dialog", { name: "New album" });
}
const fill = async (dialog: HTMLElement, title: string, description = "") => {
  await fireEvent.input(
    within(dialog).getByRole("textbox", { name: "Title" }),
    { target: { value: title } },
  );
  await fireEvent.input(
    within(dialog).getByRole("textbox", { name: "Description" }),
    {
      target: { value: description },
    },
  );
};
/** What the dialog's alert says, once it says something. */
const failure = (dialog: HTMLElement) =>
  waitFor(() => {
    const text = within(dialog).getByRole("alert").textContent;
    expect(text).not.toBe("");
    return text;
  });
const submit = (dialog: HTMLElement) =>
  fireEvent.click(within(dialog).getByRole("button", { name: "Create album" }));
/** Opens the dialog, types a title and submits. */
async function create(title = "Summer") {
  const dialog = await openDialog();
  await fill(dialog, title);
  await submit(dialog);
  return dialog;
}

describe("New album dialog", () => {
  it("new_album_validates_title", async () => {
    const app = await ready(() => made(2));
    const dialog = await openDialog();

    await submit(dialog);
    expect(within(dialog).getByText("Enter a title")).not.toBeNull();
    expect(
      within(dialog)
        .getByRole("textbox", { name: "Title" })
        .getAttribute("aria-invalid"),
    ).toBe("true");

    await fill(dialog, "   ");
    await submit(dialog);
    expect(within(dialog).getByText("Enter a title")).not.toBeNull();

    await fill(dialog, "x".repeat(201));
    await submit(dialog);
    expect(
      within(dialog).getByText("A title is at most 200 characters"),
    ).not.toBeNull();

    await fill(dialog, "Summer", "d".repeat(2001));
    await submit(dialog);
    expect(
      within(dialog).getByText("A description is at most 2000 characters"),
    ).not.toBeNull();
    expect(app.creates).toHaveLength(0);
  });

  it("server_validation_shows_field_error", async () => {
    await ready(() => validation("/title", "That title is not allowed"));
    const dialog = await openDialog();
    await fill(dialog, "Summer");

    await submit(dialog);

    expect(
      await within(dialog).findByText("That title is not allowed"),
    ).not.toBeNull();
    expect(
      within(dialog)
        .getByRole("textbox", { name: "Title" })
        .getAttribute("aria-invalid"),
    ).toBe("true");
    expect(screen.queryByRole("dialog", { name: "New album" })).not.toBeNull();
  });

  it("forbidden_shows_inline_message", async () => {
    await ready(() => problem("Forbidden", 403, "urn:stube:problem:forbidden"));
    const dialog = await openDialog();
    await fill(dialog, "Summer");

    await submit(dialog);

    expect(await failure(dialog)).toContain("You can't create albums");
    expect(screen.queryByRole("dialog", { name: "New album" })).not.toBeNull();
  });

  it("retry_after_network_error_reuses_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1 ? Promise.reject(new TypeError("offline")) : made(2),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer", "Sea");
    await submit(dialog);
    await failure(dialog);

    await submit(dialog);

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    expect(app.creates).toHaveLength(2);
    expect(app.creates[0]?.key).toMatch(/^".+"$/);
    expect(app.creates[1]?.key).toBe(app.creates[0]?.key);
    expect(app.creates[1]?.body).toEqual({
      title: "Summer",
      description: "Sea",
    });
  });

  it("retry_after_5xx_reuses_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1 ? problem("Broke", 503) : made(2),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);
    await failure(dialog);

    await submit(dialog);

    await waitFor(() => {
      expect(app.creates).toHaveLength(2);
    });
    expect(app.creates[1]?.key).toBe(app.creates[0]?.key);
    expect(app.creates[0]?.key).not.toBeNull();
  });

  it("edit_after_failure_uses_new_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1 ? problem("Broke", 503) : made(2),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);
    await failure(dialog);

    await fill(dialog, "Summer 2");
    await submit(dialog);

    await waitFor(() => {
      expect(app.creates).toHaveLength(2);
    });
    expect(app.creates[1]?.key).not.toBe(app.creates[0]?.key);
  });

  it("retry_after_403_uses_new_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1
        ? problem("Forbidden", 403, "urn:stube:problem:forbidden")
        : made(2),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);
    await failure(dialog);

    await submit(dialog);

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    expect(app.creates).toHaveLength(2);
    expect(app.creates[1]?.key).not.toBe(app.creates[0]?.key);
    expect(app.creates[1]?.body).toEqual(app.creates[0]?.body);
  });

  it("retry_after_validation_problem_uses_new_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1 ? validation("/title", "Not allowed") : made(2),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);
    await within(dialog).findByText("Not allowed");

    await submit(dialog);

    await waitFor(() => {
      expect(app.creates).toHaveLength(2);
    });
    expect(app.creates[1]?.key).not.toBe(app.creates[0]?.key);
  });

  it("created_album_is_inserted_and_announced", async () => {
    const app = await ready(() => made(2, "Summer"));

    await create("Summer");

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    const tiles = screen.getAllByRole("listitem");
    expect(tiles[0]?.textContent).toContain("Summer");
    expect(tiles[0]?.textContent).toContain("0 items");
    expect(tiles[1]?.textContent).toContain("Album 1");
    expect(pageStatus().textContent).toBe("Album created");
    expect(document.activeElement).toBe(tiles[0]?.querySelector("button"));
    expect(app.albumRequests()).toHaveLength(1);
  });

  it("created_album_in_an_empty_list_shows_the_list", async () => {
    await ready(() => made(2, "First"), []);
    await screen.findByText("No albums yet");

    await create("First");

    await waitFor(() => {
      expect(screen.getAllByRole("listitem")[0]?.textContent).toContain(
        "First",
      );
    });
    expect(screen.queryByText("No albums yet")).toBeNull();
  });

  it("success_then_reopen_same_title_uses_new_key", async () => {
    const app = await ready((_sent, count) => made(count + 1));

    await create("Summer");
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    await create("Summer");
    await waitFor(() => {
      expect(app.creates).toHaveLength(2);
      expect(screen.getAllByRole("listitem")).toHaveLength(3);
    });

    expect(app.creates[1]?.key).not.toBe(app.creates[0]?.key);
    expect(app.creates[1]?.body).toEqual(app.creates[0]?.body);
  });

  it("close_and_reopen_uses_new_key", async () => {
    const app = await ready((_sent, count) =>
      count === 1 ? problem("Broke", 503) : made(2),
    );
    const first = await create("Summer");
    await failure(first);
    await fireEvent.click(
      within(first).getByRole("button", { name: "Cancel" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });

    await create("Summer");

    await waitFor(() => {
      expect(app.creates).toHaveLength(2);
    });
    expect(app.creates[1]?.key).not.toBe(app.creates[0]?.key);
  });

  it("cancel_returns_focus_to_opener", async () => {
    await ready(() => made(2));
    const dialog = await openDialog();

    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    expect(document.activeElement).toBe(opener());
  });

  it("submit_disabled_while_pending", async () => {
    let release: (response: Response) => void = () => undefined;
    const app = await ready(
      () =>
        new Promise<Response>((resolve) => {
          release = resolve;
        }),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");

    await submit(dialog);
    const button = within(dialog).getByRole("button", { name: "Create album" });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(button.getAttribute("aria-busy")).toBe("true");
    await submit(dialog);
    const form = dialog.querySelector("form");
    if (!form) throw new Error("expected the form");
    await fireEvent.submit(form);

    expect(app.creates).toHaveLength(1);
    release(made(2));
    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
  });

  it("cancel_is_blocked_while_pending", async () => {
    let release: (response: Response) => void = () => undefined;
    await ready(
      () =>
        new Promise<Response>((resolve) => {
          release = resolve;
        }),
    );
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);

    expect(
      within(dialog).getByRole<HTMLButtonElement>("button", { name: "Cancel" })
        .disabled,
    ).toBe(true);
    const escape = new Event("cancel", { cancelable: true });
    dialog.dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    expect(screen.queryByRole("dialog", { name: "New album" })).not.toBeNull();

    release(made(2, "Summer"));
    await waitFor(() => {
      expect(screen.getAllByRole("listitem")[0]?.textContent).toContain(
        "Summer",
      );
    });
    expect(pageStatus().textContent).toBe("Album created");
  });

  it("lost_response_conflict_then_replay_creates_one_album", async () => {
    // The gateway: a key whose request still runs answers 409 `conflict` and stores nothing; once it
    // has finished, the same key replays the stored 201.
    const store: unknown[] = [];
    const finished = new Set<string>();
    const app = await ready((sent, count) => {
      const key = sent.key ?? "";
      if (count === 1) {
        store.push(created(2, "Summer"));
        return Promise.reject(new TypeError("the answer was lost"));
      }
      if (!finished.has(key)) {
        finished.add(key);
        return problem("Conflict", 409, "urn:stube:problem:conflict");
      }
      return made(2, "Summer");
    });
    const said = recordStatus(pageStatus());
    const dialog = await openDialog();
    await fill(dialog, "Summer");

    await submit(dialog);
    expect(await failure(dialog)).toContain("Check your connection");
    await submit(dialog);
    await waitFor(() => {
      expect(within(dialog).getByRole("alert").textContent).toBe(
        "Still creating this album. Try again in a moment.",
      );
    });
    await submit(dialog);

    await waitFor(() => {
      expect(screen.queryByRole("dialog", { name: "New album" })).toBeNull();
    });
    expect(app.creates).toHaveLength(3);
    expect(new Set(app.creates.map((sent) => sent.key)).size).toBe(1);
    expect(app.creates[0]?.key).toMatch(/^".+"$/);
    expect(store).toHaveLength(1);
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(said.stop().filter((text) => text === "Album created")).toHaveLength(
      1,
    );
  });

  it("create_completion_after_leaving_albums_is_ignored", async () => {
    let release: () => void = () => undefined;
    const store: unknown[] = [];
    const app = open("/albums", {
      albums: () =>
        pageOf([album(1), ...store.map(() => album(7, { title: "Summer" }))]),
      create: () =>
        new Promise<Response>((resolve) => {
          release = () => {
            store.push(created(7, "Summer"));
            resolve(made(7, "Summer"));
          };
        }),
    });
    await within(
      await screen.findByRole("region", { name: "Albums" }),
    ).findByRole("button", { name: "New album" });
    const dialog = await openDialog();
    await fill(dialog, "Summer");
    await submit(dialog);

    app.ctx.navigate("/");
    await screen.findByRole("listbox", { name: "Photo timeline" });
    const focused = document.activeElement;
    release();
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(pageStatus().textContent).toBe("");
    expect(document.activeElement).toBe(focused);

    app.ctx.navigate("/albums");
    expect(await screen.findByText("Summer")).not.toBeNull();
    expect(app.albumRequests()).toHaveLength(2);
  });
});
