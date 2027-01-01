<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Spinner } from "@stube/ui";
  import { audienceNote } from "./add-text.ts";
  import { getAlbum } from "./albums.ts";
  import { addAlbumTexts } from "./texts/add-en.ts";
  import { callerId, memberNames } from "./members.ts";

  /**
   * Who will see the photos a person adds to an album, their own or shared with them, as the server
   * says it now. `ready` turns true once that is on screen; until then nothing may be added.
   */
  let {
    api,
    signal,
    id,
    ready = $bindable(false),
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** The global album id. A note is made for one album: another album is another note. */
    id: string;
    ready?: boolean;
  } = $props();

  const texts = addAlbumTexts();
  const me = callerId();
  let phase: "loading" | "error" | "refused" | "ready" = $state("loading");
  let text = $state("");

  async function load(album: string, own: AbortSignal): Promise<void> {
    phase = "loading";
    ready = false;
    try {
      const [found, names] = await Promise.all([
        getAlbum(api, album, own),
        memberNames(api, own),
      ]);
      if (own.aborted) return;
      if (!found.audience) {
        phase = "refused";
        return;
      }
      text = audienceNote(found.audience, found, names, me, texts);
      phase = "ready";
      ready = true;
    } catch {
      if (!own.aborted) phase = "error";
    }
  }

  let controller = new AbortController();
  function start(): void {
    controller.abort();
    controller = new AbortController();
    void load(id, AbortSignal.any([signal, controller.signal]));
  }
  $effect(() => {
    start();
    return () => {
      controller.abort();
      ready = false;
    };
  });
</script>

<div class="audience" role="status">
  {#if phase === "loading"}
    <Spinner label={texts.audience.loading} />
  {:else if phase === "error"}
    <p>{texts.audience.failed}</p>
    <Button size="sm" onclick={start}>{texts.audience.tryAgain}</Button>
  {:else}
    <p>{phase === "refused" ? texts.audience.refused : text}</p>
  {/if}
</div>

<style>
  .audience {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
  }
  .audience p {
    margin: 0;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
