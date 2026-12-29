<script lang="ts">
  import { Checkbox } from "@stube/ui";
  import type { SvelteSet } from "svelte/reactivity";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    apps,
    chosen,
    named,
  }: {
    apps: readonly string[];
    /** Changed in place as boxes are ticked. */
    chosen: SvelteSet<string>;
    /** What an app is called. */
    named: (app: string) => string;
  } = $props();
</script>

<fieldset>
  <legend class="type-meta">{t.access.apps}</legend>
  {#each apps as app (app)}
    <Checkbox
      label={named(app)}
      checked={chosen.has(app)}
      onchange={(on) => {
        if (on) chosen.add(app);
        else chosen.delete(app);
      }}
    />
  {/each}
</fieldset>

<style>
  fieldset {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-block-end: var(--space-2);
    padding: 0;
  }
</style>
