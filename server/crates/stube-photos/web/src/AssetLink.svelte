<script lang="ts">
  /**
   * The canonical `/asset/{id}` route: one asset in the viewer, over the timeline. The asset read
   * carries no favourite or archive flag, so the viewer offers neither; a `403` and a `404` look
   * alike, as an asset the member cannot see and one that does not exist must.
   */
  import { ProblemError, type ApiAccess } from "@stube/sdk";
  import { Button, ProblemView, Spinner } from "@stube/ui";
  import type PhotoViewer from "./Viewer.svelte";
  import { fetchAsset, noCaptureDate, type AssetDetails } from "./asset.ts";
  import type { TimelineAsset } from "./timeline.ts";
  import { photosTexts } from "./texts/index.ts";

  let {
    Viewer,
    id,
    api,
    locale,
    signal,
    status = $bindable("loading"),
    openFile,
    canDownload,
    canAddToAlbum,
    onclose,
  }: {
    /** Handed over: an import here would make the page load it as a file of its own at the start. */
    Viewer: typeof PhotoViewer;
    /** The global asset id, `null` for a route that does not name one. */
    id: string | null;
    api: ApiAccess;
    /** The member's language, for dates. */
    locale?: string | undefined;
    signal: AbortSignal;
    /** Whether the viewer is up; the page keeps the timeline hidden until it is. */
    status?: "loading" | "ready" | "unavailable" | "error";
    openFile: (fileId: string) => Promise<void>;
    canDownload: boolean;
    canAddToAlbum: boolean;
    /** The viewer was closed, or the member chose the way back. */
    onclose: () => void;
  } = $props();

  const texts = photosTexts();
  let item: TimelineAsset | null = $state(null);
  let open = $state(false);
  let assetId: string | null = $state(null);
  let problem: ProblemError | null = $state(null);
  let heading: HTMLElement | undefined = $state();
  let run = 0;

  /** A failure without a problem of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown): ProblemError =>
    error instanceof ProblemError && error.type !== "about:blank"
      ? error
      : new ProblemError(
          {
            type: "urn:stube:problem:internal",
            title:
              error instanceof ProblemError
                ? error.title
                : texts.link.loadFailed,
            status: error instanceof ProblemError ? error.status : 500,
          },
          new Response(null, { status: 500 }),
        );

  function shown(wanted: string, details: AssetDetails): TimelineAsset {
    return {
      id: wanted,
      taken_local: details.taken_local,
      ...(noCaptureDate(details) && { no_capture_date: true }),
      w: details.width ?? null,
      h: details.height ?? null,
      kind: details.kind,
      duration_ms: details.duration_ms ?? null,
      has_motion: details.has_motion,
      favourite: false,
      archived: false,
      thumbhash: null,
      thumb_v: "",
    };
  }

  async function load(wanted: string | null): Promise<void> {
    const mine = ++run;
    open = false;
    item = null;
    problem = null;
    if (wanted === null) {
      status = "unavailable";
      return;
    }
    status = "loading";
    try {
      const details = await fetchAsset(
        api,
        { id: wanted },
        signal,
        texts.details.failed,
      );
      if (mine !== run) return;
      item = shown(wanted, details);
      assetId = wanted;
      open = true;
      status = "ready";
    } catch (error) {
      if (mine !== run || signal.aborted) return;
      if (
        error instanceof ProblemError &&
        (error.status === 404 || error.status === 403)
      ) {
        status = "unavailable";
      } else {
        problem = asProblem(error);
        status = "error";
      }
    }
  }

  $effect(() => {
    void load(id);
    return () => {
      run += 1;
    };
  });
  $effect(() => {
    if (status === "unavailable" || status === "error") heading?.focus();
  });
</script>

{#if status === "ready" && item}
  <Viewer
    bind:open
    bind:assetId
    items={[item]}
    {api}
    {locale}
    {openFile}
    {canDownload}
    canChangeState={false}
    {canAddToAlbum}
    {signal}
    {onclose}
  />
{:else}
  <section class="state" aria-label={texts.viewer.photo}>
    {#if status === "loading"}
      <Spinner label={texts.link.loading} />
    {:else}
      <h1 tabindex="-1" bind:this={heading}>
        {status === "unavailable" ? texts.link.unavailable : texts.viewer.photo}
      </h1>
      {#if status === "error" && problem}
        <ProblemView
          {problem}
          onretry={() => {
            void load(id);
          }}
        />
      {/if}
      <Button variant="quiet" onclick={onclose}>{texts.link.back}</Button>
    {/if}
  </section>
{/if}

<style>
  .state {
    display: grid;
    flex: 1;
    gap: var(--space-3);
    place-content: center;
    justify-items: center;
    padding: var(--space-6);
  }
  h1 {
    margin: 0;
    outline: none;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
</style>
