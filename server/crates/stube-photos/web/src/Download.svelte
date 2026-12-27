<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import Lazy from "./Lazy.svelte";
  import type { Target } from "./download.ts";

  /**
   * **Download** for a selection or an album, fetched when it is first shown: the part that asks for
   * a ZIP and says what is coming is not needed before somebody has something to download. It is
   * self-contained, so a bar or a header places it and nothing else.
   */
  let {
    api,
    signal,
    target,
    locale,
    compact = false,
    label,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    target: Target;
    locale?: string | undefined;
    /** Draws the button as an icon. */
    compact?: boolean;
    /** The button's words where "Download" alone would not say of what. */
    label?: string | undefined;
  } = $props();
</script>

<Lazy load={() => import("./DownloadButton.svelte")}>
  {#snippet children({ default: DownloadButton })}
    <DownloadButton {api} {signal} {target} {locale} {compact} {label} />
  {/snippet}
</Lazy>
