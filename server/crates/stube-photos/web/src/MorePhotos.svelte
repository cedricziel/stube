<script lang="ts">
  import { Button, Spinner } from "@stube/ui";
  import { whenNear } from "./when-near.ts";

  /**
   * The end of a list whose next page is not read yet: the page is asked for before the person gets
   * here. After a failure nothing is asked for until they press "Try again".
   */
  let {
    now,
    problem,
    after,
    onmore,
    area = $bindable(),
  }: {
    now: "idle" | "loading" | "error";
    /** What a failed page says. */
    problem: string;
    /** Changes with each page: the list may still end near the person after one. */
    after: unknown;
    /** `again` after a failure, when the person asks. */
    onmore: (again?: boolean) => Promise<void>;
    area?: HTMLElement | undefined;
  } = $props();

  let retrying = $state(false);

  async function retry(): Promise<void> {
    if (now === "loading") return;
    // The button stays, and with it the focus, until the page is there.
    retrying = true;
    await onmore(true);
    retrying = false;
  }

  $effect(() => {
    if (!area || after === null || now === "error") return undefined;
    return whenNear(area, () => {
      if (now === "idle") void onmore();
    });
  });
</script>

<div class="more" data-more bind:this={area}>
  {#if now === "error" || retrying}
    <p>{problem}</p>
    <Button loading={now === "loading"} onclick={retry}>Try again</Button>
  {:else if now === "loading"}
    <Spinner label="Loading more photos" />
  {/if}
</div>

<style>
  /* As tall while it waits as with its button, so that nothing moves. */
  .more {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    justify-content: center;
    min-block-size: var(--space-12);
  }
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
