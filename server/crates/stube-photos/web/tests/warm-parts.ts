import { beforeAll } from "vitest";

// Many parts are fetched when first opened. On a busy machine that takes longer than a test waits
// for an element, so each file fetches them before its tests.
const parts = import.meta.glob([
  "../src/**/*.svelte",
  "../src/asset-rows.ts",
  "../src/download.ts",
  "../src/faces-in-photo.ts",
  "../src/preview-wait.ts",
  "../src/texts/de-formal.ts",
  "../src/texts/de.ts",
  "../../../../../web/packages/ui/src/SharePanelBody.svelte",
]);
beforeAll(async () => {
  // A test that holds a part back names it, so that it is not waited for here.
  const held = (globalThis as { heldParts?: string[] }).heldParts ?? [];
  // A test may mock a part to fail; it says so itself.
  await Promise.allSettled(
    Object.entries(parts)
      .filter(([path]) => !held.includes(path))
      .map(([, load]) => load()),
  );
}, 60_000);
