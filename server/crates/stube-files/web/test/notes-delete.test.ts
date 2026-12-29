import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { Desk } from "../src/notes/desk.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import {
  type NotesServer,
  BOOK,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const UNDO = { name: "Undo" };
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(server: NotesServer, note = GARDEN) {
  const app = openNotes(server, notePath(note));
  cleanup.push(() => app.unmount());
  const press = async (): Promise<void> => {
    fireEvent.click(
      await app.ui.findByRole("menuitem", { name: "Delete", hidden: true }),
    );
  };
  return { ...app, press };
}
const page = (ui: ReturnType<typeof openNotes>["ui"]): HTMLElement =>
  ui.getByRole("textbox", { name: "Text of Garden" });
const sent = (server: NotesServer, method: string): string[] =>
  server.log.filter(
    (line) => line.startsWith(method) && /nodes|restore/.test(line),
  );

describe("Deleting a note", () => {
  it("a_deleted_note_comes_back_with_undo", async () => {
    const server = filled();
    const { ui, el, press } = open(server);
    await press();
    const undo = await ui.findByRole("button", UNDO);
    expect(ui.getByText("Garden is in the trash.")).toBeTruthy();
    expect([...server.trash.keys()]).toEqual([GARDEN]);
    await waitFor(() => {
      expect(ui.queryByRole("treeitem", { name: "Garden" })).toBeNull();
    });
    expect(document.activeElement).toBe(undo);
    expect(await axeViolations(el)).toEqual([]);

    fireEvent.click(undo);
    await waitFor(() => {
      expect(textOf(page(ui))).toBe("Beans in May");
    });
    expect(ui.getByRole("treeitem", { name: "Garden" })).toBeTruthy();
    expect(ui.queryByRole("button", UNDO)).toBeNull();
    expect(server.trash.size).toBe(0);
  });

  it("text_typed_last_is_saved_before", async () => {
    const server = filled();
    const { ui, press } = open(server);
    await ui.findByRole("textbox", { name: "Text of Garden" });
    write(page(ui), "Beans in May, peas in June");
    await press();
    fireEvent.click(await ui.findByRole("button", UNDO));
    await waitFor(() => {
      expect(textOf(page(ui))).toBe("Beans in May, peas in June");
    });
  });

  it("text_that_cannot_be_saved_keeps_the_note", async () => {
    const server = filled();
    server.fail = (method, path) =>
      method === "PUT" && path.endsWith("/content")
        ? problem(403, "urn:stube:problem:forbidden", "Not allowed")
        : undefined;
    const { ui, press } = open(server);
    await ui.findByRole("textbox", { name: "Text of Garden" });
    write(page(ui), "Peas");
    await press();
    await ui.findByRole("button", { name: "Save note" });
    expect(sent(server, "DELETE")).toEqual([]);
    expect(textOf(page(ui))).toBe("Peas");
  });

  it("a_refusal_is_told_and_the_note_stays", async () => {
    const server = filled();
    let refused: string | null = null;
    server.fail = (method, _, init) => {
      if (method !== "DELETE") return undefined;
      refused = new Headers(init.headers).get("idempotency-key");
      return problem(403, "urn:stube:problem:forbidden", "Not allowed");
    };
    const { ui, press, calls } = open(server);
    await press();
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toMatch(/^Garden was not deleted\. /);
    });
    expect(ui.queryByRole("button", UNDO)).toBeNull();
    expect(textOf(page(ui))).toBe("Beans in May");
    expect(
      ui.getByRole("region", { name: "Garden" }).closest("[inert]"),
    ).toBeNull();

    server.fail = undefined;
    await press();
    await ui.findByRole("button", UNDO);
    expect(refused).not.toBeNull();
    expect(server.keys, "a refusal is not asked for again").not.toContain(
      refused,
    );
  });

  it("the_text_can_be_reached_again_when_deleting_breaks_off", async () => {
    const server = filled();
    const { ui, press, calls } = open(server);
    await ui.findByRole("textbox", { name: "Text of Garden" });
    const broken = vi
      .spyOn(Desk.prototype, "save")
      .mockRejectedValue(new Error("broken"));
    cleanup.push(() => {
      broken.mockRestore();
    });
    write(page(ui), "Beans in May, peas in June");
    await press();
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toMatch(/^Garden was not deleted\. /);
      expect(page(ui).closest("[inert]")).toBeNull();
    });
    expect(sent(server, "DELETE")).toEqual([]);
    expect(textOf(page(ui))).toBe("Beans in May, peas in June");
    broken.mockRestore();
    await press();
    fireEvent.click(await ui.findByRole("button", UNDO));
    await waitFor(() => {
      expect(textOf(page(ui))).toBe("Beans in May, peas in June");
    });
  });

  it("a_note_whose_folder_is_gone_is_said_to_be_in_files", async () => {
    const server = filled();
    const { ui, press, calls } = open(server, PACKING);
    await press();
    const undo = await ui.findByRole("button", UNDO);
    server.folders.delete(folderId(2));
    fireEvent.click(undo);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe(
        "Packing list is back, but its folder is gone. Look for it in Files.",
      );
    });
    expect(calls.navigate.at(-1)?.path ?? "").not.toContain("/note/");
  });

  it("a_taken_name_is_told", async () => {
    const server = filled();
    const { ui, press, calls } = open(server);
    await press();
    const undo = await ui.findByRole("button", UNDO);
    server.files.set(fileId(99), {
      name: "Garden.md",
      parent: BOOK,
      text: "Another",
      version: 1,
    });
    fireEvent.click(undo);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe(
        "Garden is back as Garden (1), because another note has its name now.",
      );
    });
  });

  it("a_failed_undo_can_be_pressed_again", async () => {
    const server = filled();
    const { ui, press, calls } = open(server);
    await press();
    const undo = await ui.findByRole("button", UNDO);
    // As the server does: a refusal is kept for its key and given again, an error is not.
    const kept = new Map<string | null, () => Response>();
    const tried: (string | null)[] = [];
    let status = 503;
    server.fail = (_, path, init) => {
      if (!path.endsWith("/restore")) return undefined;
      const key = new Headers(init.headers).get("idempotency-key");
      tried.push(key);
      const again = kept.get(key);
      if (again) return again();
      const now = status;
      if (now === 200) return undefined;
      const answer = (): Response =>
        problem(now, "urn:stube:problem:unavailable", "Not now");
      if (now < 500) kept.set(key, answer);
      return answer();
    };
    const pressed = async (times: number): Promise<void> => {
      fireEvent.click(ui.getByRole("button", UNDO));
      await waitFor(() => {
        expect(tried).toHaveLength(times);
        expect(
          calls.toast.filter(({ message }) =>
            message.startsWith("Garden is still in the trash. "),
          ),
        ).toHaveLength(times);
      });
    };
    expect(undo).toBeTruthy();
    await pressed(1);
    status = 403;
    await pressed(2);
    expect(tried[1], "the server may have done the first").toBe(tried[0]);
    status = 200;
    fireEvent.click(ui.getByRole("button", UNDO));
    await waitFor(() => {
      expect(textOf(page(ui))).toBe("Beans in May");
    });
    expect(tried).toHaveLength(3);
    expect(tried[2], "a refusal is not asked for again").not.toBe(tried[1]);
  });

  it("deleted_twice_is_sent_twice", async () => {
    const server = filled();
    const { ui, press } = open(server);
    await press();
    fireEvent.click(await ui.findByRole("button", UNDO));
    await waitFor(() => {
      expect(textOf(page(ui))).toBe("Beans in May");
    });
    await press();
    await ui.findByRole("button", UNDO);
    expect(server.trash.size).toBe(1);
    expect(new Set(server.keys).size).toBe(3);
  });

  it("who_may_only_view_cannot_delete", async () => {
    const server = filled();
    server.books.splice(
      0,
      1,
      ...server.books.map((one) => ({ ...one, can_edit: false })),
    );
    const { ui } = open(server);
    await ui.findByText("Beans in May");
    expect(
      ui.queryByRole("menuitem", { name: "Delete", hidden: true }),
    ).toBeNull();
  });
});
