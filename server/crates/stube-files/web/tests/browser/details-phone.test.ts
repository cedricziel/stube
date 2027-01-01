import { screen, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import {
  arrow,
  iPhone,
  touchScreen,
} from "../../../../../../web/packages/ui/test/iphone.ts";
import { pathId } from "../../src/api.ts";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "../../test/fixtures.ts";

// Loaded before the tests: on a busy machine that takes most of the first one's time.
beforeAll(async () => {
  await import("../../src/Paperwork.svelte");
}, 60_000);

let unmount: (() => unknown) | undefined;
afterEach(async () => {
  vi.restoreAllMocks();
  await unmount?.();
  unmount = undefined;
  window.scrollTo(0, 0);
  document.body.removeAttribute("style");
  document.body.replaceChildren();
});

const box = (element: Element): DOMRect => element.getBoundingClientRect();

/** The paperwork form of a letter in Details, with the field `label` in use. */
async function filling(label: string, width: number, height: number) {
  await page.viewport(width, height);
  document.body.style.margin = "0";
  touchScreen();
  const file = node(fileId(40), "Letter.pdf", {
    media_type: "application/pdf",
  });
  const el = document.createElement("div");
  document.body.append(el);
  const app = mount(
    el,
    filesContext({
      api: {
        ...SPACES,
        ...folder(node(HOME, ""), [file]),
        [`GET /api/files/v1/nodes/${pathId(file.id)}/paperwork`]: {
          paperwork: null,
          etag: '"1"',
          can_edit: true,
          suggested: {
            supplier: "Stadtwerke",
            document_date: "2026-11-03",
            amount_minor: 8420,
            currency: "EUR",
          },
        },
      },
    }),
  );
  unmount = () => app.unmount();
  const { keyboard } = await iPhone(el);
  (await screen.findByText("Letter.pdf")).click();
  const toolbar = screen.queryByRole("button", { name: "Details" });
  if (toolbar) toolbar.click();
  else {
    screen.getByRole("button", { name: "More" }).click();
    (await screen.findByRole("menuitem", { name: "Details" })).click();
  }
  const details = await screen.findByRole("complementary", { name: "Details" });
  const form = within(details);
  (
    await form.findByRole("button", { name: "Add sender, date and amount" })
  ).click();
  // The form starts in its first field.
  await waitFor(() => {
    expect(document.activeElement).toBe(form.getByLabelText("Sender"));
  });
  const field = form.getByLabelText(label);
  field.focus();
  return {
    details,
    field,
    save: form.getByRole("button", { name: "Save" }),
    form,
    keyboard,
  };
}

const SCREENS: [string, number, number, number, number][] = [
  ["upright", 390, 635, 384, 251],
  ["upright at 150 percent", 268, 397, 256, 141],
  ["sideways", 750, 219, 50, 119],
  ["sideways at 150 percent", 500, 146, 36, 107],
];

it.each(
  SCREENS.flatMap(([name, ...sizes]) =>
    ["Sender", "Amount"].map((label) => [name, label, ...sizes] as const),
  ),
)(
  "the_field_and_save_stay_above_the_keyboard: %s, %s",
  async (name, label, width, height, left, moved) => {
    const { details, field, save, keyboard } = await filling(
      label,
      width,
      height,
    );
    keyboard(left, moved);
    await waitFor(() => {
      expect(document.activeElement).toBe(field);
      expect(box(field).top).toBeGreaterThan(-1);
      expect(box(field).bottom).toBeLessThan(left + 1);
      // Upright, the whole form has room above the keyboard.
      if (name === "upright")
        expect(box(save).bottom).toBeLessThanOrEqual(left);
    });
    // Elsewhere a finger brings Save there. This is as far as it can scroll.
    details.scrollTop = details.scrollHeight;
    expect(box(save).bottom).toBeLessThanOrEqual(left);
  },
);

it.each(SCREENS)(
  "safaris_arrow_goes_from_sender_to_the_date: %s",
  async (_, width, height, left, moved) => {
    const { field, form, keyboard } = await filling("Sender", width, height);
    keyboard(left, moved);
    await waitFor(() => {
      expect(box(field).bottom).toBeLessThan(left + 1);
      expect(arrow(field)).toBe(form.getByLabelText("Date on it"));
    });
  },
);
