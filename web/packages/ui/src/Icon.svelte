<script lang="ts">
  import sprite from "@stube/tokens/icons.svg?url";
  import type { IconName } from "./types.ts";

  let { name, size = "md" }: { name: IconName; size?: "sm" | "md" | "lg" } =
    $props();
</script>

<svg class="icon {size}" aria-hidden="true" focusable="false">
  <use href="{sprite}#icon-{name}" />
</svg>

<style>
  .icon {
    flex: none;
    width: var(--icon-md);
    height: var(--icon-md);
  }
  .sm {
    width: var(--icon-sm);
    height: var(--icon-sm);
  }
  .lg {
    width: var(--icon-lg);
    height: var(--icon-lg);
  }
</style>
