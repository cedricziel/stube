<script lang="ts">
  import { Button, Spinner } from "@stube/ui";
  import { photosTexts } from "./texts/index.ts";
  import { whenNear } from "./when-near.ts";

  /**
   * The end of a list whose next page is not read yet: the page is asked for before the person gets
   * here. After a failure nothing is asked for until they press "Try again".
   */
  let {
    now,
    problem,
    says = false,
    after,
    onmore,
    area = $bindable(),
  }: {
    now: "idle" | "loading" | "error";
    /** What a failed page says. */
    problem: string;
    /** Says the failure to a screen reader too, where the owner has no other place that does. */
    says?: boolean;
    /** Changes with each page: the list may still end near the person after one. */
    after: unknown;
    /** `again` after a failure, when the person asks. */
    onmore: (again?: boolean) => Promise<void>;
    area?: HTMLElement | undefined;
  } = $props();

  const texts = photosTexts();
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
  {#if says}
    <!-- Here before there is something to say, and empty while it tries, so that each failure is said. -->
    <span class="said" role="status">{now === "error" ? problem : ""}</span>
  {/if}
  {#if now === "error" || retrying}
    <p aria-hidden={says || undefined}>{problem}</p>
    <Button loading={now === "loading"} onclick={retry}>
      {texts.more.retry}
    </Button>
  {:else if now === "loading"}
    <Spinner label={texts.more.loading} />
  {/if}
</div>

<style>
  /* As tall while it waits as with its button, so that nothing moves. */
  .more {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    justify-content: center;
    min-block-size: var(--space-12);
  }
  .said {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
