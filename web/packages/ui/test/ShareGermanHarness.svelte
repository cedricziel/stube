<script lang="ts">
  import { provideUiTexts, SharePanel, type UiTexts } from "@stube/ui";
  import type { ComponentProps } from "svelte";
  import { untrack } from "svelte";

  let {
    texts,
    panel,
  }: { texts: UiTexts; panel: ComponentProps<typeof SharePanel> } = $props();
  untrack(() => {
    provideUiTexts(texts);
  });
</script>

<SharePanel {...panel} />
