import { cleanup, render } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import Menu from "../src/Menu.svelte";

afterEach(cleanup);

it("shows_the_word_on_the_key_and_keeps_the_key_name", () => {
  const { container } = render(Menu, {
    id: "actions",
    label: "Actions",
    items: [
      {
        id: "trash",
        label: "In den Papierkorb",
        hint: "Delete",
        keyLabel: "Entf",
        onselect: () => undefined,
      },
    ],
  });
  const item = container.querySelector("[role=menuitem]");
  expect(item?.getAttribute("aria-keyshortcuts")).toBe("Delete");
  expect(item?.querySelector(".hint")?.textContent.trim()).toBe("Entf");
});
