<script lang="ts">
  import type { ComponentProps } from "svelte";
  import { Button, Dialog } from "@stube/ui";
  import Lazy from "./Lazy.svelte";
  import { linksTexts } from "./texts/links-en.ts";
  import { photosTexts } from "./texts/index.ts";
  import type PhotoLinkBody from "./PhotoLinkBody.svelte";

  /**
   * "Share link" for one photo: what the link gives, then the object's links. The dialog is here
   * at once, so focus has its place while the rest is fetched.
   */
  let {
    open = $bindable(false),
    ...rest
  }: ComponentProps<typeof PhotoLinkBody> & { open?: boolean } = $props();

  const title = photosTexts().viewer.shareLink;
  const words = linksTexts();
</script>

<Dialog bind:open {title}>
  {#if open}
    <Lazy load={() => import("./PhotoLinkBody.svelte")}>
      {#snippet children({ default: Body })}
        <Body {...rest} />
      {/snippet}
    </Lazy>
  {/if}
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {words.close}
    </Button>
  {/snippet}
</Dialog>
