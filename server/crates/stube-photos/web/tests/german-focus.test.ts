import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { de } from "../src/texts/de.ts";
import { asset, json, open } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

beforeAll(polyfillDialog);
afterEach(() => {
  vi.restoreAllMocks();
});

const places = () =>
  within(screen.getByRole("navigation", { name: "Bereiche in Fotos" }));

describe("Focus in the German window", () => {
  it("stays_on_the_chosen_tab_of_a_narrow_window", async () => {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(390);
    open("/", { texts: de });
    await screen.findByRole("option", { name: /^Foto vom/ });
    const albums = places().getByRole("button", { name: /^Alben/ });
    albums.focus();

    await fireEvent.click(albums);

    await waitFor(() => {
      const chosen = places().getByRole("button", { name: /^Alben/ });
      expect(chosen.getAttribute("aria-current")).toBe("page");
      expect(document.activeElement).toBe(chosen);
    });
  });

  it("goes_to_the_current_view_when_the_grid_has_gone", async () => {
    let archived = false;
    open("/", {
      texts: de,
      other: (url) => {
        if (url.pathname !== "/api/photos/v1/assets/state") return undefined;
        archived = true;
        return json({ results: [{ id: asset(1), status: "updated" }] });
      },
      timeline: () => (archived ? json({ buckets: [] }) : undefined),
    });
    const photo = await screen.findByRole("option", { name: /^Foto vom/ });
    await fireEvent.click(screen.getByRole("button", { name: "Auswählen" }));
    await fireEvent.click(photo);
    const archive = screen.getByRole("button", { name: "Archivieren" });
    archive.focus();

    await fireEvent.click(archive);

    await waitFor(() => {
      expect(document.activeElement).toBe(
        places().getByRole("button", { name: "Mediathek" }),
      );
    });
  });
});
