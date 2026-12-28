import { beforeAll } from "vitest";

// The album page is fetched when first opened. Transforming it on a busy machine takes longer
// than a test waits for an element, so each file fetches it before its tests.
beforeAll(async () => {
  // A test may mock the page to fail; it says so itself.
  await import("../src/AlbumDetail.svelte").catch(() => undefined);
}, 60_000);
