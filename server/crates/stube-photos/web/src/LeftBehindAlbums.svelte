<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, EmptyState } from "@stube/ui";
  import { audienceOf, deleteLeftBehind, type LeftBehindAlbum } from "./left-behind.ts";

  /**
   * Shared albums whose owner left the household, for a household owner to end. They may not see
   * what is in them, so no photo, cover or count is named.
   */
  let {
    api,
    signal,
    albums,
    names,
    onback,
    ondeleted,
    onannounce,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    albums: readonly LeftBehindAlbum[];
    names: ReadonlyMap<string, string>;
    onback: () => void;
    ondeleted: (id: string) => void;
    onannounce: (message: string) => void;
  } = $props();

  let heading: HTMLElement | undefined = $state();
  let open = $state(false);
  let chosen: LeftBehindAlbum | null = $state(null);
  /** One key per chosen album, so a retry after a lost answer is the same request. */
  let key = "";
  let deleting = $state(false);
  let notice: string | null = $state(null);
  let done: string | null = $state(null);
  const left = (): boolean => signal.aborted;

  function ask(album: LeftBehindAlbum): void {
    if (chosen?.id !== album.id) key = crypto.randomUUID();
    chosen = album;
    notice = null;
    done = null;
    open = true;
  }

  async function confirm(): Promise<void> {
    const album = chosen;
    if (deleting || album === null) return;
    deleting = true;
    notice = null;
    try {
      await deleteLeftBehind(api, album.id, key, signal);
      if (left()) return;
      open = false;
      chosen = null;
      done = `“${album.title}” is deleted.`;
      onannounce(done);
      ondeleted(album.id);
      // The button that opened the question is gone with its row.
      await tick();
      heading?.focus();
    } catch (error) {
      if (left()) return;
      notice =
        error instanceof ProblemError ? error.title : "Could not delete the album. Try again.";
    } finally {
      deleting = false;
    }
  }

  onMount(() => {
    heading?.focus();
  });
</script>

<div class="head">
  <Button variant="quiet" onclick={onback}>Back to Albums</Button>
</div>
<h1 class="heading" tabindex="-1" bind:this={heading}>Albums left behind</h1>
{#if done}<p class="note">{done}</p>{/if}
{#if albums.length === 0}
  <EmptyState icon="photos" title="No albums left behind" />
{:else}
  <p class="note">
    The people who shared these albums have left the household, so only a household owner can delete
    them.
  </p>
  <ul class="list">
    {#each albums as album (album.id)}
      <li class="row">
        <div class="words">
          <span class="title">{album.title}</span>
          <span class="note">{names.get(album.left_by) ?? "Someone who left"} · {audienceOf(album)}</span>
        </div>
        <Button
          aria-label={`Delete: ${album.title}`}
          onclick={() => {
            ask(album);
          }}>Delete</Button
        >
      </li>
    {/each}
  </ul>
{/if}

<Dialog
  bind:open
  title="Delete album"
  description={chosen
    ? `Delete “${chosen.title}”? The album is deleted for everyone who can see it. No photo is deleted: the photos stay with their owners.`
    : undefined}
>
  <div role="alert">{#if notice}<p class="problem">{notice}</p>{/if}</div>
  {#snippet actions()}
    <Button
      disabled={deleting}
      onclick={() => {
        open = false;
      }}>Cancel</Button
    >
    <Button variant="danger" loading={deleting} onclick={confirm}>Delete album</Button>
  {/snippet}
</Dialog>

<style>
  .head {
    display: flex;
  }
  .heading {
    margin: 0;
    outline: none;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .note {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding: var(--space-3) 0;
    border-bottom: 1px solid var(--line);
  }
  .words {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .title {
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .problem {
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
