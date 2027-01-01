<script lang="ts">
  import { Cover } from "@stube/ui";
  import type { HTMLButtonAttributes } from "svelte/elements";

  /** Somebody on one line: their face and name, as a button. */
  let {
    picture,
    name,
    detail,
    ...rest
  }: {
    picture: string;
    name: string;
    /** A short word after the name. */
    detail?: string | undefined;
  } & HTMLButtonAttributes = $props();
</script>

<button type="button" class="row" {...rest}>
  <span class="picture">
    <Cover src={picture} icon="people" shape="round" />
  </span>
  <span class="name">{name}</span>
  {#if detail}<span class="detail">{detail}</span>{/if}
</button>

<style>
  .row {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    box-sizing: border-box;
    inline-size: 100%;
    min-block-size: var(--touch-target);
    padding: var(--space-1) var(--space-2);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }
  .row:hover {
    background: var(--surface-hover);
  }
  .row:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .row[aria-pressed="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .row:disabled {
    opacity: var(--opacity-disabled);
    cursor: default;
  }
  .picture {
    flex: none;
    inline-size: var(--space-8);
  }
  .name {
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .detail {
    margin-inline-start: auto;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
