<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { allowed, SharePanel, Spinner } from "@stube/ui";
  import { fetchAsset } from "./asset.ts";
  import { linksTexts } from "./texts/links-en.ts";

  /** What the "Share link" dialog shows, fetched when the dialog is first opened. */
  let {
    ctx,
    id,
    motion,
  }: {
    ctx: ModuleContext;
    /** The global asset id. */
    id: string;
    /** A Live Photo: the link shows its still alone. */
    motion: boolean;
  } = $props();

  const words = linksTexts();

  /** A link shows the preview, so there is none to make before it exists. */
  let preview = $state<{ id: string; state: string } | null>(null);
  $effect(() => {
    const asked = id;
    const gone = new AbortController();
    preview = null;
    void Promise.all([
      fetchAsset(ctx.api, { id: asked }, gone.signal),
      allowed(ctx.api, "share", asked, gone.signal),
    ]).then(
      ([{ state }, may]) => {
        preview = { id: asked, state: may ? state : "forbidden" };
      },
      (error: unknown) => {
        if (gone.signal.aborted) return;
        console.error(error);
        preview = { id: asked, state: "unknown" };
      },
    );
    return () => {
      gone.abort();
    };
  });

  const formats = {
    date: (iso: string): string =>
      new Intl.DateTimeFormat(ctx.session.locale, {
        dateStyle: "medium",
        timeZone: ctx.session.timeZone,
      }).format(new Date(iso)),
  };
</script>

{#if preview?.id !== id}
  <Spinner label={words.checking} />
{:else if preview.state === "ready"}
  <p>{words.gives}</p>
  {#if motion}<p>{words.noMotion}</p>{/if}
  {#key id}
    <SharePanel
      {ctx}
      object={id}
      {formats}
      people={false}
      password
      heading={false}
    />
  {/key}
{:else if preview.state === "pending"}
  <p>{words.pending}</p>
{:else if preview.state === "forbidden"}
  <p>{words.forbidden}</p>
{:else if preview.state === "failed"}
  <p>{words.unshowable}</p>
{:else}
  <p role="alert">{words.unchecked}</p>
{/if}

<style>
  p {
    margin: 0 0 var(--space-2);
  }
</style>
