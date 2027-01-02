import { beforeAll } from "vitest";

// Many parts are fetched when first opened. On a busy machine that takes longer than a test waits
// for an element, so each file fetches them before its tests.
const parts = import.meta.glob([
  "../src/**/*.svelte",
  "../src/{document-text,nextcloud-archive}.ts",
  "../src/note-{follow,guest,heading,save,tick}.ts",
  "../src/notes/{desk,join}.ts",
  "../src/texts/{de,de-formal,note-en}.ts",
  "../../../../../web/packages/ui/src/SharePanelBody.svelte",
]);
beforeAll(async () => {
  // A test may mock a part to fail; it says so itself.
  await Promise.allSettled(Object.values(parts).map((load) => load()));
}, 60_000);
