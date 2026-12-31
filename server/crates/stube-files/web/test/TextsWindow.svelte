<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import NoteView from "../src/NoteView.svelte";
  import { parseNote } from "../src/note-tree.ts";
  import type { Entry } from "../src/notes/api.ts";
  import Versions from "../src/notes/Versions.svelte";
  import { provideTexts, type WindowTexts } from "../src/texts/context.ts";

  /** A window in the language of `texts`, with a note and its versions open. */
  let {
    texts,
    ctx,
    note,
    source,
  }: {
    texts: WindowTexts;
    ctx: ModuleContext;
    note: Entry;
    source: string;
  } = $props();
  // svelte-ignore state_referenced_locally
  provideTexts(texts);
  let open = $state(true);
  const tree = $derived(parseNote(source) ?? []);
</script>

<NoteView {tree} />
<Versions {ctx} {note} {open} onrestored={() => undefined} />
