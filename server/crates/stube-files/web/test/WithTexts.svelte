<script lang="ts">
  import type { Component } from "svelte";
  import { provideTexts, type WindowTexts } from "../src/texts/context.ts";

  /** One component in a window that speaks the language of `texts`. */
  let {
    texts,
    shows: Shown,
    given,
  }: {
    texts: WindowTexts;
    shows: Component<Record<string, unknown>>;
    given: Record<string, unknown>;
  } = $props();
  // svelte-ignore state_referenced_locally
  provideTexts(texts);
</script>

<Shown {...given} />
