<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { focusedElement, IconButton } from "@stube/ui";
  import { areaQuestion, listClusters, placeName } from "./map.ts";
  import { mapTexts } from "./texts/map-en.ts";

  /** The title line above the photos of an area: the way back to the map, and where it is. */
  let {
    api,
    signal,
    area,
    compact,
    onback,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** `west,south,east,north`; `null` for an address of no area. */
    area: string | null;
    /** On a phone the buttons of the page move to a further line. */
    compact: boolean;
    onback: () => void;
  } = $props();

  const texts = mapTexts();
  let name: string | undefined = $state();
  let heading: HTMLElement | undefined = $state();

  onMount(() => {
    if (area !== null)
      listClusters(api, areaQuestion(area), signal).then(
        ([only]) => {
          name = only && placeName(only);
        },
        // The photos below say what is wrong.
        () => undefined,
      );
    void tick().then(() => {
      const at = focusedElement();
      if (!at || at === document.body) heading?.focus();
    });
  });
</script>

<div class={["head", { compact }]}>
  <IconButton icon="chevron-left" label={texts.back} onclick={onback} />
  <h1 bind:this={heading} tabindex="-1" title={name}>{name ?? texts.area}</h1>
</div>

<style>
  .head {
    display: flex;
    flex: 1;
    gap: var(--space-2);
    align-items: center;
    min-inline-size: 0;
  }
  .head.compact {
    display: contents;
  }
  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h1:focus {
    outline: none;
  }
  h1:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
</style>
