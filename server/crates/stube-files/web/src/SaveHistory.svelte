<script lang="ts">
  import { Button, Dialog, listMembers } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onMount, untrack } from "svelte";
  import {
    type FileVersions,
    type SavedVersion,
    versions,
    restoreVersion,
    newKey,
    toProblem,
  } from "./api.ts";
  import type { Formats } from "./format.ts";

  /**
   * A file's earlier saves in Details: every one of a Markdown note, one for any other file.
   * Shows nothing to a person the server does not let see them.
   */
  let {
    ctx,
    id,
    name,
    formats,
    refresh,
  }: {
    ctx: ModuleContext;
    id: string;
    name: string;
    formats: Formats;
    refresh: () => void;
  } = $props();
  let history = $state<FileVersions>();
  let chosen = $state<SavedVersion>();
  let names = $state.raw<ReadonlyMap<string, string>>();
  let open = $state(false);
  let busy = $state(false);
  let undo = $state(false);
  let message = $state("");
  let retry = $state(false);
  let attempt: { version: number; key: string } | undefined;
  const controller = new AbortController();
  const signal = AbortSignal.any([
    untrack(() => ctx.signal),
    controller.signal,
  ]);
  const all = $derived(history?.keeps_all === true);
  const heading = $derived(all ? "Versions" : "Previous save");
  const title = $derived(
    all
      ? "Restore this version?"
      : undo
        ? "Undo this restore?"
        : "Restore previous save?",
  );
  onMount(() => {
    void load();
    return () => {
      controller.abort();
    };
  });

  const account = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

  async function loadNames(): Promise<void> {
    try {
      const members = await listMembers(ctx.api, signal);
      names = new Map(members.map((m) => [account(m.id), m.display_name]));
    } catch (error) {
      if (!signal.aborted) console.error(error);
    }
  }

  /** "Saved <when> by <who>", or what is known of a save from before all were kept. */
  function saved(version: SavedVersion): string {
    if (!version.saved_at)
      return `Replaced ${formats.date(version.replaced_at)}`;
    const who =
      version.saved_by && names
        ? ` by ${names.get(account(version.saved_by)) ?? "someone who left"}`
        : "";
    return `Saved ${formats.date(version.saved_at)}${who}`;
  }

  function gone(): void {
    history = undefined;
    message = "History is no longer available.";
  }

  async function load(): Promise<void> {
    history = undefined;
    message = "";
    retry = false;
    undo = false;
    attempt = undefined;
    try {
      history = await versions(ctx.api, id, signal);
      if (history.keeps_all && !names) void loadNames();
    } catch (error) {
      if (
        !signal.aborted &&
        toProblem(error).type !== "urn:stube:problem:not-found"
      ) {
        message = "Could not load earlier saves.";
        retry = true;
      }
    }
  }

  async function more(): Promise<void> {
    if (!history?.next_cursor || busy) return;
    busy = true;
    message = "";
    try {
      const next = await versions(ctx.api, id, signal, history.next_cursor);
      // The first page's tag stays: a restore must fail if the note changed since it was shown.
      history = {
        ...history,
        items: [...(history.items ?? []), ...(next.items ?? [])],
        next_cursor: next.next_cursor ?? null,
      };
    } catch (error) {
      if (toProblem(error).type === "urn:stube:problem:not-found") gone();
      else message = "Could not load more versions.";
    } finally {
      busy = false;
    }
  }

  function ask(version?: SavedVersion): void {
    chosen = version;
    open = true;
  }

  async function restore(): Promise<void> {
    const version = chosen?.version ?? history?.previous?.version;
    if (!history || version === undefined || busy) return;
    busy = true;
    message = "";
    if (attempt?.version !== version) attempt = { version, key: newKey() };
    try {
      history = await restoreVersion(
        ctx.api,
        id,
        version,
        history.content_etag,
        attempt.key,
        signal,
      );
      attempt = undefined;
      if (history.keeps_all) message = "Version restored.";
      else {
        message = undo ? "Restore undone." : "Previous save restored.";
        undo = !undo;
      }
      if (!signal.aborted) refresh();
    } catch (error) {
      const problem = toProblem(error);
      if (problem.type === "urn:stube:problem:precondition-failed") {
        history = undefined;
        message = "The file changed. Refresh history before restoring.";
        retry = true;
      } else if (problem.type === "urn:stube:problem:not-found") {
        gone();
      } else if (problem.type === "urn:stube:problem:insufficient-storage") {
        message = "Storage is full. Nothing was changed.";
      } else {
        message = "Could not confirm the restore. Try again.";
      }
    } finally {
      busy = false;
      open = false;
    }
  }
</script>

{#if history ?? message}
  <section aria-label={heading}>
    <h3>{heading}</h3>
    {#if message}<p role="status">{message}</p>{/if}
    {#if history && all}
      <p>All versions are kept and use storage.</p>
      {#if history.items?.length}
        <ul aria-label="Versions">
          {#each history.items as version (version.version)}
            <li>
              <span>{saved(version)} · {formats.size(version.size)}</span>
              <Button
                variant="quiet"
                aria-label="Restore: {saved(version)}"
                disabled={busy}
                onclick={() => {
                  ask(version);
                }}
              >
                Restore
              </Button>
            </li>
          {/each}
        </ul>
        {#if history.next_cursor}
          <Button loading={busy} onclick={() => void more()}>
            Show more versions
          </Button>
        {/if}
      {:else}
        <p>No earlier versions yet.</p>
      {/if}
    {:else if history?.previous}
      <p>
        Replaced {formats.date(history.previous.replaced_at)} · {formats.size(
          history.previous.size,
        )}
      </p>
      <p>Files keeps one previous save.</p>
      <Button
        onclick={() => {
          ask();
        }}
        disabled={busy}
      >
        {undo ? "Undo restore" : "Restore previous save"}
      </Button>
    {:else if history}
      <p>No previous save yet.</p>
    {/if}
    {#if retry || (history && !history.previous && !history.items?.length)}
      <Button onclick={() => void load()}>Refresh history</Button>
    {/if}
  </section>
{/if}

<Dialog bind:open {title}>
  <p>
    Anyone with access to <strong>{name}</strong> will see the restored
    contents.
    {#if chosen}
      {saved(chosen)}. The current contents are kept as a version.
    {:else}
      The current contents will become the previous save.
    {/if}
  </p>
  {#snippet actions()}
    <Button
      variant="quiet"
      disabled={busy}
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void restore()}>
      Restore
    </Button>
  {/snippet}
</Dialog>

<style>
  section {
    margin-block-start: var(--space-4);
    display: grid;
    justify-items: start;
    gap: var(--space-2);
  }
  h3 {
    margin: 0;
    font: var(--type-label);
  }
  p {
    margin: 0;
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    justify-self: stretch;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-block: var(--space-1);
    border-block-end: 1px solid var(--line);
    font: var(--type-meta);
  }
  li span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
