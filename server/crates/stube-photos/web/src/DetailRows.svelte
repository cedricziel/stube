<script lang="ts">
  import { Button } from "@stube/ui";
  import type { AssetDetails } from "./asset.ts";
  import { detailRows } from "./asset-rows.ts";
  import { photosTexts } from "./texts/index.ts";

  /** What the viewer's panel says about one photo, fetched when the panel is first opened. */
  let {
    details,
    locale,
    openFile,
  }: {
    details: AssetDetails;
    locale?: string | undefined;
    openFile: (fileId: string) => Promise<void>;
  } = $props();

  const texts = photosTexts();
  const sourceFile = $derived(details.source?.file);
  let opening: "idle" | "busy" | "failed" = $state("idle");

  function showInFiles(): void {
    if (!sourceFile || opening === "busy") return;
    opening = "busy";
    openFile(sourceFile).then(
      () => {
        opening = "idle";
      },
      () => {
        opening = "failed";
      },
    );
  }
</script>

<dl>
  {#each detailRows(details, locale, texts) as [term, value] (term)}
    <dt>{term}</dt>
    <dd class={{ prose: term === texts.details.date }}>{value}</dd>
  {/each}
</dl>
{#if sourceFile}
  <Button size="sm" loading={opening === "busy"} onclick={showInFiles}>
    {texts.details.showInFiles}
  </Button>
  {#if opening === "failed"}
    <p class="problem" role="status">{texts.details.filesFailed}</p>
  {/if}
{/if}

<style>
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }
  dt {
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  dd {
    margin: 0;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .prose {
    hyphens: auto;
  }
  dl ~ :global(button) {
    margin-block-start: var(--space-3);
  }
  .problem {
    margin: 0;
    color: var(--ink-muted);
  }
</style>
