<script lang="ts">
  import { Button, Dialog, Icon, listMembers, Spinner } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import {
    type FileVersions,
    versions,
    restoreVersion,
    newKey,
    toProblem,
  } from "./api.ts";
  import type { Formats } from "./format.ts";
  import { type Save, type Sitting, sittings } from "./sittings.ts";

  /** Pages read at once for a sitting that has not ended: about ten hours of writing. */
  const PAGES = 6;
  /** A sitting with more saves is shown before its beginning is known. */
  const ENDLESS = 1000;

  /**
   * A file's earlier saves in Details: every one of a Markdown note, one for any other file. Those
   * of a note are shown as sittings, which open to the single saves.
   * Shows nothing to a person the server does not let see them.
   */
  let {
    ctx,
    id,
    name,
    formats,
    refresh,
    alone = false,
  }: {
    ctx: ModuleContext;
    id: string;
    name: string;
    formats: Formats;
    refresh: () => void;
    /** It has a dialog of its own, which names it, waits and says when there is nothing to see. */
    alone?: boolean;
  } = $props();
  let history = $state<FileVersions>();
  let chosen = $state<Save>();
  /** The sittings that are open, by the number of their newest save. */
  const opened = new SvelteSet<string>();
  let names = $state.raw<ReadonlyMap<string, string>>();
  let open = $state(false);
  let busy = $state(false);
  let undo = $state(false);
  let message = $state("");
  let retry = $state(false);
  let loading = $state(true);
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
      ? chosen
        ? saved(chosen)
        : "Version"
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

  const who = ({ saved_by }: Save): string | undefined =>
    saved_by && names
      ? (names.get(account(saved_by)) ?? "someone who left")
      : undefined;

  /** "Saved <when> by <who>", or what is known of a save from before all were kept. */
  function saved(version: Save): string {
    if (!version.saved_at)
      return version.replaced_at
        ? `Replaced ${formats.date(version.replaced_at)}`
        : "Saved";
    const by = who(version);
    return `Saved ${formats.date(version.saved_at)}${by ? ` by ${by}` : ""}`;
  }

  function groupsOf(read: FileVersions): Sitting[] {
    const now: Save[] = read.current ? [read.current] : [];
    return sittings(
      [...now, ...(read.items ?? [])],
      Boolean(read.next_cursor),
    );
  }
  const wholeOf = (groups: readonly Sitting[]): readonly Sitting[] =>
    groups.filter((group) => group.whole);
  /** A sitting that goes on in the next page waits for it, unless it would never end. */
  const groups = $derived.by((): readonly Sitting[] => {
    if (!history || !all) return [];
    const found = groupsOf(history);
    const whole = wholeOf(found);
    const last = found.at(-1);
    return !whole.length || (last && last.saves.length > ENDLESS)
      ? found
      : whole;
  });

  /** "Today, 10:40 – 11:05, Anna", and only its end while its beginning is not here. */
  function titled({ saves, whole }: Sitting): string {
    const [last] = saves;
    const first = saves.at(-1);
    if (!last?.saved_at || !first?.saved_at) return last ? saved(last) : "";
    const when = whole
      ? formats.span(first.saved_at, last.saved_at)
      : `Until ${formats.date(last.saved_at)}`;
    const by = who(last);
    return by ? `${when}, ${by}` : when;
  }
  const keyOf = ({ saves: [last] }: Sitting): string =>
    String(last?.version ?? "now");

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
    loading = true;
    try {
      history = await onward(await versions(ctx.api, id, signal), 0);
      if (history.keeps_all && !names) void loadNames();
    } catch (error) {
      if (
        !signal.aborted &&
        toProblem(error).type !== "urn:stube:problem:not-found"
      ) {
        message = "Could not load earlier saves.";
        retry = true;
      }
    } finally {
      loading = false;
    }
  }

  /** `from` with further pages, until one more sitting is whole. */
  async function onward(from: FileVersions, had: number): Promise<FileVersions> {
    let read = from;
    for (let page = 1; page < PAGES && read.next_cursor; page++) {
      if (!read.keeps_all || wholeOf(groupsOf(read)).length > had) break;
      read = await joined(read);
    }
    return read;
  }

  async function joined(read: FileVersions): Promise<FileVersions> {
    const next = await versions(
      ctx.api,
      id,
      signal,
      read.next_cursor ?? undefined,
    );
    // The first page's tag stays: a restore must fail if the note changed since it was shown.
    return {
      ...read,
      items: [...(read.items ?? []), ...(next.items ?? [])],
      next_cursor: next.next_cursor ?? null,
    };
  }

  async function more(): Promise<void> {
    if (!history?.next_cursor || busy) return;
    busy = true;
    message = "";
    try {
      const had = wholeOf(groupsOf(history)).length;
      history = await onward(await joined(history), had);
    } catch (error) {
      if (toProblem(error).type === "urn:stube:problem:not-found") gone();
      else message = "Could not load more versions.";
    } finally {
      busy = false;
    }
  }

  function ask(version?: Save): void {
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
      if (history.keeps_all) {
        await load();
        message = "Version restored.";
      }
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

{#snippet back(save: Save, words: string)}
  {#if save.version === undefined}
    <span class="now">Current</span>
  {:else}
    <Button
      variant="quiet"
      aria-label="Show: {words}"
      disabled={busy}
      onclick={() => {
        ask(save);
      }}
    >
      Show
    </Button>
  {/if}
{/snippet}
{#snippet line(save: Save, words: string)}
  <div class="line">
    <span>{words} · {formats.size(save.size)}</span>
    {@render back(save, words)}
  </div>
{/snippet}

{#if history ?? message}
  <section aria-label={heading}>
    {#if !alone}<h3>{heading}</h3>{/if}
    {#if message}<p role="status">{message}</p>{/if}
    {#if history && all}
      <p>All versions are kept and use storage.</p>
      {#if history.items?.length}
        <ul aria-label="Versions">
          {#each groups as group (keyOf(group))}
            {@const [last] = group.saves}
            {@const key = keyOf(group)}
            {#if last && group.whole && group.saves.length === 1}
              <li>{@render line(last, saved(last))}</li>
            {:else if last}
              <li>
                <div class="line">
                  <button
                    type="button"
                    class="sitting"
                    aria-expanded={opened.has(key)}
                    onclick={() => {
                      if (!opened.delete(key)) opened.add(key);
                    }}
                  >
                    <Icon
                      name={opened.has(key) ? "chevron-down" : "chevron-right"}
                      size="sm"
                    />
                    <span>
                      {titled(group)}{group.whole
                        ? ` · ${String(group.saves.length)} saves`
                        : ""}
                    </span>
                  </button>
                  {@render back(last, titled(group))}
                </div>
                {#if opened.has(key)}
                  <ul aria-label="Saves: {titled(group)}">
                    {#each group.saves as save (save.version ?? "now")}
                      <li>{@render line(save, saved(save))}</li>
                    {/each}
                    {#if group.before}
                      <li>
                        {@render line(
                          group.before,
                          `Before this: ${saved(group.before)}`,
                        )}
                      </li>
                    {/if}
                  </ul>
                {/if}
              </li>
            {/if}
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
{:else if alone && loading}
  <Spinner label="Loading versions" />
{:else if alone}
  <p>There are no versions of this note that you can see.</p>
{/if}

<Dialog bind:open {title}>
  {#if open && chosen?.version !== undefined}
    {@const { version } = chosen}
    {#await import("./SavedText.svelte") then { default: SavedText }}
      <SavedText {ctx} {id} {version} />
    {:catch}
      <p role="status">Could not load this version.</p>
    {/await}
  {/if}
  <p>
    {#if chosen}
      If you restore this version, anyone with access to
      <strong>{name}</strong> will see it. The current contents are kept as a version.
    {:else}
      Anyone with access to <strong>{name}</strong> will see the restored
      contents. The current contents will become the previous save.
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
      {chosen ? "Back" : "Cancel"}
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
    border-block-end: 1px solid var(--line);
  }
  li li:last-child {
    border-block-end: none;
  }
  li ul {
    padding-inline-start: var(--space-6);
    border-block-start: 1px solid var(--line);
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-block-size: var(--control-lg);
    padding-block: var(--space-1);
    font: var(--type-meta);
  }
  .sitting {
    display: flex;
    align-items: center;
    align-self: stretch;
    gap: var(--space-2);
    min-inline-size: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .line span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .line .now {
    flex: none;
    color: var(--ink-muted);
    padding-inline: var(--space-3);
  }
</style>
