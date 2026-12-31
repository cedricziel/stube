<script lang="ts">
  import { untrack } from "svelte";
  import {
    provideUiTexts,
    UploadPanel,
    type UiTexts,
    type UploadRow,
  } from "../../src/index.ts";

  const {
    texts,
    rows,
    progress = false,
  }: {
    texts: UiTexts;
    rows: readonly UploadRow[];
    progress?: boolean;
  } = $props();
  provideUiTexts(untrack(() => texts));
  const none = (): void => undefined;
</script>

<UploadPanel
  collapsible
  {progress}
  {rows}
  {...progress ? { onpause: none } : {}}
  onretry={none}
  oncancel={none}
  onclear={none}
/>
