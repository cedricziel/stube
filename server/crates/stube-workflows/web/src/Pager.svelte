<script lang="ts">
  import { Button } from "@stube/ui";
  let {
    moreFailed,
    moreLabel,
    retryLabel,
    loadingMore,
    hasMore,
    onmore,
  }: {
    moreFailed: string;
    moreLabel: string;
    retryLabel: string;
    loadingMore: boolean;
    hasMore: boolean;
    onmore: () => void;
  } = $props();
</script>

{#if moreFailed}<p role="alert">{moreFailed}</p>{/if}
{#if hasMore}
  <div class="more">
    <Button loading={loadingMore} disabled={loadingMore} onclick={onmore}>
      {moreFailed ? retryLabel : moreLabel}
    </Button>
  </div>
{/if}

<style>
  .more {
    display: flex;
    justify-content: center;
    padding: var(--space-3);
  }
  p[role="alert"] {
    margin: 0;
    color: var(--danger);
    overflow-wrap: anywhere;
  }
</style>
