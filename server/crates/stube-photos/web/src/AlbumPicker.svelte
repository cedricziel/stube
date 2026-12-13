<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, Icon, ProblemView, Spinner } from "@stube/ui";
  import { countLabel, listAlbums, type AlbumSummary, type PickerOutcome } from "./albums.ts";
  import NewAlbumDialog from "./NewAlbumDialog.svelte";

  let {
    open = $bindable(false),
    api,
    signal,
    onsubmit,
    ondone,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** Adds to the chosen album; the picker closes when it answers ok. */
    onsubmit: (album: AlbumSummary) => Promise<PickerOutcome>;
    /** The add worked and the picker has closed, focus back where it was; `message` is the news. */
    ondone?: (message: string) => void;
  } = $props();

  const group = $props.id();
  let form: HTMLFormElement | undefined = $state();
  let items: readonly AlbumSummary[] = $state([]);
  let nextCursor: string | null = $state(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let chosen: string | null = $state(null);
  let message: string | null = $state(null);
  let retrying = $state(false);
  let creating = $state(false);
  /** The news of an add that worked, for the moment the dialog has closed. */
  let done: string | null = null;

  /** Counts the openings, closings and re-reads; an answer for an earlier one is dropped. */
  let session = $state(0);
  /** The session whose add is running. */
  let pending: number | null = $state(null);
  const submitting = $derived(pending === session);
  const selected = $derived(items.find((item) => item.id === chosen) ?? null);

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now !== wasOpen) {
      untrack(() => {
        session += 1;
        if (now) {
          chosen = null;
          message = null;
          retrying = false;
          done = null;
          void load();
        }
      });
    }
    wasOpen = now;
  });

  // Escape would close the dialog on an add that has not answered yet.
  $effect(() => {
    const dialog = form?.closest("dialog");
    if (!dialog) return;
    const keep = (event: Event) => {
      if (submitting) event.preventDefault();
    };
    dialog.addEventListener("cancel", keep);
    return () => {
      dialog.removeEventListener("cancel", keep);
    };
  });

  const asProblem = (error: unknown): ProblemError =>
    error instanceof ProblemError && error.type !== "about:blank"
      ? error
      : new ProblemError(
          {
            type: "urn:stube:problem:internal",
            title: error instanceof ProblemError ? error.title : "The albums could not be loaded",
            status: error instanceof ProblemError ? error.status : 500,
          },
          new Response(null, { status: 500 }),
        );

  async function load(): Promise<void> {
    const mine = session;
    status = "loading";
    problem = null;
    more = "idle";
    try {
      const page = await listAlbums(api, null, signal);
      if (mine !== session) return;
      items = page.items;
      nextCursor = page.nextCursor;
      status = "ready";
    } catch (error) {
      if (signal.aborted || mine !== session) return;
      problem = asProblem(error);
      status = "error";
    }
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    const mine = session;
    const holdsFocus =
      form?.querySelector("[data-more]")?.contains(document.activeElement) ?? false;
    more = "loading";
    try {
      const page = await listAlbums(api, nextCursor, signal);
      if (mine !== session) return;
      // A page can repeat an album that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      const fresh = page.items.filter((item) => !shown.has(item.id));
      items = [...items, ...fresh];
      nextCursor = page.nextCursor;
      more = "idle";
      if (holdsFocus && page.nextCursor === null) {
        await tick();
        if (mine === session) focusAlbum(fresh[0]?.id ?? chosen ?? items[0]?.id ?? "");
      }
    } catch {
      if (signal.aborted || mine !== session) return;
      more = "error";
    }
  }

  function focusAlbum(id: string): void {
    form?.querySelector<HTMLElement>(`input[data-album-id="${id}"]`)?.focus();
  }

  function choose(album: AlbumSummary): void {
    chosen = album.id;
    message = null;
    retrying = false;
  }

  async function submit(album: AlbumSummary | null = selected): Promise<void> {
    if (submitting || !album) return;
    const mine = session;
    pending = mine;
    message = null;
    try {
      const outcome = await onsubmit(album);
      if (mine !== session) return;
      if (outcome.ok) {
        done = outcome.message ?? "";
        open = false;
        return;
      }
      message = outcome.message;
      retrying = outcome.retry === true;
      if (outcome.refresh) {
        chosen = null;
        session += 1;
        void load();
      }
    } catch {
      if (mine !== session) return;
      message = "The photos couldn't be added";
      retrying = true;
    } finally {
      if (pending === mine) pending = null;
    }
  }

  function closed(): void {
    const news = done;
    done = null;
    if (news !== null) ondone?.(news);
  }

  /** The album a create made is listed first and chosen, and the add to it follows. */
  function created(album: AlbumSummary): void {
    items = [album, ...items.filter((item) => item.id !== album.id)];
    choose(album);
    void submit(album);
  }
</script>

<Dialog bind:open title="Add to album" onclose={closed}>
  <form
    bind:this={form}
    class="form"
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    {#if status === "loading"}
      <div class="state"><Spinner label="Loading albums" /></div>
    {:else if status === "error" && problem}
      <ProblemView {problem} onretry={load} />
    {:else if items.length === 0}
      <p class="empty">You have no albums yet. Create one to add these photos to it.</p>
    {:else}
      <fieldset class="albums" disabled={submitting}>
        <legend class="legend">Choose an album</legend>
        {#each items as album (album.id)}
          <label class="row">
            <input
              type="radio"
              name={group}
              data-album-id={album.id}
              checked={chosen === album.id}
              onchange={() => {
                choose(album);
              }}
            />
            <span class="title">{album.title}</span>
            <span class="count">{countLabel(album.count)}</span>
          </label>
        {/each}
      </fieldset>
      {#if more === "error"}<p class="count">More albums could not be loaded.</p>{/if}
      {#if nextCursor !== null}
        <div data-more>
          <Button loading={more === "loading"} onclick={showMore}>Show more albums</Button>
        </div>
      {/if}
    {/if}
    <div role="alert">
      {#if message}<p class="message"><Icon name="error" size="sm" />{message}</p>{/if}
    </div>
  </form>
  {#snippet actions()}
    <Button
      disabled={submitting}
      onclick={() => {
        creating = true;
      }}
    >
      New album
    </Button>
    <Button
      disabled={submitting}
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="primary"
      disabled={selected === null}
      loading={submitting}
      onclick={() => void submit()}
    >
      {retrying ? "Retry" : "Add"}
    </Button>
  {/snippet}
</Dialog>

<NewAlbumDialog
  bind:open={creating}
  {api}
  {signal}
  oncreated={created}
  onfocus={(album: AlbumSummary) => {
    focusAlbum(album.id);
  }}
  onfailed={(text: string) => {
    message = text;
  }}
/>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }
  .state {
    display: grid;
    place-items: center;
  }
  .albums {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
    max-height: 50vh;
    overflow-y: auto;
  }
  .legend {
    padding: 0;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--text-muted);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    min-height: var(--space-10);
    cursor: pointer;
  }
  .title {
    flex: 1;
  }
  .count,
  .empty {
    margin: 0;
    color: var(--text-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .message {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
