import { render, screen } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { expect, it } from "vitest";
import Mounted from "../src/Mounted.svelte";
import { de } from "../src/texts/de.ts";
import { PHOTOS_TEXTS } from "../src/texts/index.ts";

it("says_how_far_the_mounted_folders_are_read", async () => {
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const mounted = { total: 1204, waiting: 1084, waits_for_room: true };
  const api = {
    ...base.api,
    fetch: () =>
      Promise.resolve(Response.json({ intelligence: null, mounted })),
  };

  render(Mounted, {
    props: { api, signal: base.signal },
    context: new Map([[PHOTOS_TEXTS, de]]),
  });

  const line = await screen.findByText(/Festplatten des Servers/);
  expect(line.textContent.replace(/\s+/g, " ").trim()).toBe(
    "Bisher sind 120 von 1.204 Fotos und Videos aus Ordnern auf den Festplatten des Servers eingelesen. " +
      "Der Server ist fast voll. Es geht weiter, wenn wieder mehr Platz ist.",
  );
});
