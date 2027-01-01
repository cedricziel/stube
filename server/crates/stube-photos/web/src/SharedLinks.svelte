<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    myLinks,
    ProblemView,
    Spinner,
    unshare,
  } from "@stube/ui";
  import { onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { linksTexts } from "./texts/links-en.ts";
  import { localId } from "./timeline.ts";

  /** The links the member made to single photos, each with its picture and "End link". */
  let { ctx, signal }: { ctx: ModuleContext; signal: AbortSignal } = $props();

  const words = linksTexts();

  type Link = Awaited<ReturnType<typeof myLinks>>[number];

  let links: readonly Link[] | null = $state.raw(null);
  let problem: ProblemError | null = $state.raw(null);
  let ending = $state<string | null>(null);
  let message = $state("");
  /** Links whose picture could not be read, as that of a trashed photo. */
  const unpictured = new SvelteSet<string>();
  let region: HTMLElement | undefined = $state();

  const date = (iso: string): string =>
    new Intl.DateTimeFormat(ctx.session.locale, {
      dateStyle: "medium",
      timeZone: ctx.session.timeZone,
    }).format(new Date(iso));
  const picture = (link: Link): string =>
    ctx.api.mediaUrl(
      // eslint-disable-next-line stube/generated-client -- the address of a picture
      `/api/photos/v1/assets/${encodeURIComponent(localId(link.object.id))}/thumbnail/thumb`,
    );

  async function load(): Promise<void> {
    problem = null;
    try {
      links = (await myLinks(ctx.api, signal))
        .filter((link) => link.object.type === "photos/asset")
        .sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at));
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      problem =
        error instanceof ProblemError
          ? error
          : new ProblemError(
              { type: "urn:stube:problem:internal", title: words.notLoaded },
              new Response(null, { status: 500 }),
            );
    }
  }

  async function end(id: string): Promise<void> {
    if (ending !== null) return;
    ending = id;
    message = "";
    try {
      await unshare(ctx.api, "share-links", id, signal);
    } catch (error) {
      // Gone already is what was asked for.
      if (!(error instanceof ProblemError && error.status === 404)) {
        if (!signal.aborted) message = words.notEnded;
        return;
      }
    } finally {
      ending = null;
    }
    links = links?.filter((link) => link.id !== id) ?? null;
    message = words.ended;
    await tick();
    // The button that had focus is gone with its row.
    region?.focus();
  }

  onMount(() => {
    void load();
  });
</script>

<div class="links" tabindex="-1" bind:this={region}>
  {#if problem}
    <div class="state">
      <ProblemView {problem} onretry={() => void load()} />
    </div>
  {:else if links === null}
    <div class="state"><Spinner label={words.loading} /></div>
  {:else if links.length === 0}
    <div class="state">
      <EmptyState
        icon="photos"
        title={words.none}
        description={words.noneMeaning}
      />
    </div>
  {:else}
    <ul aria-label={words.list}>
      {#each links as link (link.id)}
        <li>
          {#if unpictured.has(link.id)}
            <span
              class="picture empty"
              role="img"
              aria-label={link.object.title}
            >
              <Icon name="photos" />
            </span>
          {:else}
            <img
              class="picture"
              src={picture(link)}
              alt={link.object.title}
              width="64"
              height="64"
              onerror={() => unpictured.add(link.id)}
            />
          {/if}
          <span class="who">
            <span>{link.object.title}</span>
            <span class="meta">
              {words.expires(date(link.expires_at), link.has_password)}
            </span>
          </span>
          <Button
            variant="quiet"
            aria-label={words.endOf(link.object.title)}
            loading={ending === link.id}
            onclick={() => void end(link.id)}
          >
            {words.end}
          </Button>
        </li>
      {/each}
    </ul>
  {/if}
  <p class="status" role="status">{message}</p>
</div>

<style>
  .links {
    display: flex;
    flex: 1;
    flex-direction: column;
  }
  .state {
    display: grid;
    place-items: center;
    flex: 1;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* A long "End link" goes below rather than squeeze the name and the date. */
  li {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: var(--space-3);
    padding-block: var(--space-2);
  }
  .picture {
    flex: none;
    inline-size: var(--space-16);
    block-size: var(--space-16);
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    object-fit: cover;
  }
  .empty {
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .who {
    display: grid;
    flex: 1 1 12rem;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .meta,
  .status {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
