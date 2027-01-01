<!-- How far Photos is with the photos and videos in mounted folders, for whoever manages the household. -->
<script lang="ts">
  import { onMount } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { clientOf, type Schemas } from "./client.ts";
  import { mountedTexts } from "./texts/mounted-en.ts";

  let { api, signal }: { api: ApiAccess; signal: AbortSignal } = $props();

  /** Null for everyone who does not manage the household. */
  let photos = $state.raw<Schemas["PhotosStatus"]["mounted"]>();
  const words = mountedTexts();
  const number = new Intl.NumberFormat(words.locale);

  onMount(() => {
    let timer: ReturnType<typeof setTimeout>;
    let closed = false;
    async function read(): Promise<void> {
      try {
        const { data } = await clientOf(api).GET("/api/photos/v1/status", {
          signal,
        });
        photos = data.mounted;
      } catch {
        // The timeline itself says what is wrong; this line only stays as it was.
      }
      if (photos?.waiting && !closed && !signal.aborted)
        timer = setTimeout(() => void read(), 30_000);
    }
    void read();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  });
</script>

{#if photos?.waiting}
  <p>
    {words.read(
      number.format(photos.total - photos.waiting),
      number.format(photos.total),
    )}
    {#if photos.waits_for_room}{words.full}{/if}
  </p>
{/if}

<style>
  p {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
