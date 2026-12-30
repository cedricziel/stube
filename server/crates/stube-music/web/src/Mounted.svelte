<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { createApiClient } from "@stube/sdk/client";
  import type { components, paths } from "@stube/sdk/openapi";
  import { texts } from "./texts/index.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** Null for everyone who does not manage the household. */
  let songs = $state.raw<components["schemas"]["LibraryStatus"]["mounted"]>();
  const number = $derived(new Intl.NumberFormat(ctx.session.locale));

  onMount(() => {
    let timer: ReturnType<typeof setTimeout>;
    async function read(): Promise<void> {
      try {
        const { data } = await createApiClient<paths>(ctx.api).GET(
          "/api/music/v1/library",
          { signal: ctx.signal },
        );
        songs = data.mounted;
      } catch {
        // The library itself says what is wrong; this line only stays as it was.
      }
      if (songs?.waiting && !ctx.signal.aborted)
        timer = setTimeout(() => void read(), 30_000);
    }
    void read();
    return () => {
      clearTimeout(timer);
    };
  });
</script>

{#if songs?.waiting}
  <p>
    {texts().mounted(
      number.format(songs.total - songs.waiting),
      number.format(songs.total),
    )}
  </p>
{/if}

<style>
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
