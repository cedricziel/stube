<script lang="ts">
  /**
   * What the visitor of a share link sees: the preview of one photo. It asks for that photo
   * and its preview, and for nothing else of the library.
   */
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Spinner } from "@stube/ui";
  import { onMount } from "svelte";
  import type { Schemas } from "./client.ts";
  import { linkTexts } from "./link-texts.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  // A link's language and object never change while its page is open.
  // svelte-ignore state_referenced_locally
  const texts = linkTexts(ctx.session.locale);
  // svelte-ignore state_referenced_locally
  const uuid = ctx.intent?.objects?.[0]?.id.split(":")[3] ?? "";
  const EXTENSIONS: Record<string, string> = {
    "image/webp": "webp",
    "image/avif": "avif",
  };

  let phase = $state<
    "opening" | "shown" | "waiting" | "unshowable" | "gone" | "failed"
  >("opening");
  // How a link that ended or ran out is refused.
  const OVER = [401, 403, 410];
  let picture = $state<{ url: string; name: string }>();

  async function load() {
    phase = "opening";
    try {
      const signal = ctx.signal;
      // eslint-disable-next-line stube/generated-client -- a status and a body the typed client would not tell apart here
      const asset = await ctx.api.fetch(`/api/photos/v1/assets/${uuid}`, {
        signal,
      });
      if (asset.status === 404 || OVER.includes(asset.status)) {
        phase = "gone";
        return;
      }
      if (!asset.ok) throw new Error();
      const { state } = (await asset.json()) as Schemas["PhotosLinkAsset"];
      // Never the original, whatever the preview's state.
      if (state !== "ready") {
        phase = state === "failed" ? "unshowable" : "waiting";
        return;
      }
      const preview = await ctx.api.fetch(
        // eslint-disable-next-line stube/generated-client -- bytes: the preview, which is also the download
        `/api/photos/v1/assets/${uuid}/thumbnail/preview`,
        { signal },
      );
      if (OVER.includes(preview.status)) {
        phase = "gone";
        return;
      }
      if (!preview.ok) {
        phase = preview.status === 429 ? "failed" : "waiting";
        return;
      }
      const bytes = await preview.blob();
      picture = {
        url: URL.createObjectURL(bytes),
        name: `photo.${EXTENSIONS[bytes.type] ?? "jpg"}`,
      };
      phase = "shown";
    } catch {
      phase = "failed";
    }
  }

  function download() {
    if (!picture) return;
    const anchor = document.createElement("a");
    anchor.href = picture.url;
    anchor.download = picture.name;
    anchor.click();
  }

  onMount(() => {
    void load();
    return () => {
      if (picture) URL.revokeObjectURL(picture.url);
    };
  });
</script>

<div class="link-photo">
  {#if picture}
    <img src={picture.url} alt={texts.photo} />
    <div class="download">
      <Button variant="primary" aria-describedby="smaller" onclick={download}>
        {texts.download}
      </Button>
      <p class="note" id="smaller">{texts.smaller}</p>
    </div>
  {:else if phase === "opening"}
    <Spinner label={texts.opening} />
  {:else if phase === "gone" || phase === "unshowable"}
    <p role="status">{phase === "gone" ? texts.gone : texts.unshowable}</p>
  {:else}
    <p role="status">{phase === "waiting" ? texts.notReady : texts.failed}</p>
    <Button onclick={() => void load()}>{texts.again}</Button>
  {/if}
</div>

<style>
  .link-photo {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    justify-items: center;
    align-items: center;
    align-content: center;
    gap: var(--space-4);
    block-size: 100%;
    padding: var(--space-4);
    box-sizing: border-box;
  }
  img {
    max-inline-size: 100%;
    max-block-size: 100%;
    min-block-size: 0;
    object-fit: contain;
  }
  .download {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
  }
  p {
    margin: 0;
    text-align: center;
  }
  .note {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
