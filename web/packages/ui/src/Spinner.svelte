<script lang="ts">
  import { uiTexts } from "./texts/index.ts";
  import type { ControlSize } from "./types.ts";

  const t = uiTexts();

  let {
    label = t.loading,
    size = "md",
  }: {
    /** Its accessible name. Not a live region: announce what finished loading elsewhere. */
    label?: string;
    size?: ControlSize;
  } = $props();
</script>

<span class="spinner {size}" role="progressbar" aria-label={label}></span>

<style>
  .spinner {
    display: inline-block;
    border: 2px solid var(--line);
    border-top-color: var(--accent);
    border-radius: var(--radius-full);
    animation: spin calc(var(--duration-slow) * 3) linear infinite;
  }
  .sm {
    width: var(--icon-sm);
    height: var(--icon-sm);
  }
  .md {
    width: var(--icon-md);
    height: var(--icon-md);
  }
  .lg {
    width: var(--icon-lg);
    height: var(--icon-lg);
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
  :global([data-motion="reduce"]) .spinner {
    animation: pulse calc(var(--duration-slow) * 6) var(--easing-standard)
      infinite;
  }
</style>
