<script lang="ts">
  import { Button, Dialog, Icon, listMembers, Spinner } from "@stube/ui";
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { INSUFFICIENT_STORAGE } from "@stube/upload";
  import { onMount, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import {
    type FileVersions,
    versions,
    restoreVersion,
    newKey,
    refusedWith,
  } from "./api.ts";
  import type { Formats } from "./format.ts";
  import { type Save, type Sitting, sittings } from "./sittings.ts";
  import { versionsTexts } from "./texts/versions.ts";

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
  const t = versionsTexts();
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
  const heading = $derived(all ? t.title : t.previous);
  const title = $derived(
    all
      ? chosen
        ? saved(chosen)
        : t.one
      : undo
        ? t.restore.askUndo
        : t.restore.askPrevious,
  );
  const about = $derived(chosen ? t.restore.about : t.restore.aboutPrevious);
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
    saved_by && names ? (names.get(account(saved_by)) ?? t.left) : undefined;

  /** "Saved <when> by <who>", or what is known of a save from before all were kept. */
  function saved(version: Save): string {
    if (!version.saved_at)
      return version.replaced_at
        ? t.replacedAt(formats.date(version.replaced_at))
        : t.saved;
    return t.savedAt(formats.date(version.saved_at), who(version));
  }

  function groupsOf(read: FileVersions): Sitting[] {
    const now: Save[] = read.current ? [read.current] : [];
    return sittings([...now, ...(read.items ?? [])], Boolean(read.next_cursor));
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
      ? formats.span(first.saved_at, last.saved_at, t.today)
      : t.until(formats.date(last.saved_at));
    return t.sitting(when, who(last));
  }
  const keyOf = ({ saves: [last] }: Sitting): string =>
    String(last?.version ?? "now");

  function gone(): void {
    history = undefined;
    message = t.problems.gone;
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
        !refusedWith(error, "urn:stube:problem:not-found")
      ) {
        message = t.problems.unread;
        retry = true;
      }
    } finally {
      loading = false;
    }
  }

  /** `from` with further pages, until one more sitting is whole. */
  async function onward(
    from: FileVersions,
    had: number,
  ): Promise<FileVersions> {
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
      if (refusedWith(error, "urn:stube:problem:not-found")) gone();
      else message = t.problems.moreUnread;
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
        message = t.restore.done;
      } else {
        message = undo ? t.restore.undone : t.restore.donePrevious;
        undo = !undo;
      }
      if (!signal.aborted) refresh();
    } catch (error) {
      if (refusedWith(error, "urn:stube:problem:precondition-failed")) {
        history = undefined;
        message = t.problems.changed;
        retry = true;
      } else if (refusedWith(error, "urn:stube:problem:not-found")) {
        gone();
      } else if (
        error instanceof ProblemError &&
        error.type === INSUFFICIENT_STORAGE
      ) {
        message = t.problems.full(error);
      } else {
        message = t.problems.unsure;
      }
    } finally {
      busy = false;
      open = false;
    }
  }
</script>

{#snippet back(save: Save, words: string)}
  {#if save.version === undefined}
    <span class="now">{t.now}</span>
  {:else}
    <Button
      variant="quiet"
      aria-label={t.showOf(words)}
      disabled={busy}
      onclick={() => {
        ask(save);
      }}
    >
      {t.show}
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
      <p>{t.kept}</p>
      {#if history.items?.length}
        <ul aria-label={t.title}>
          {#each groups as group (keyOf(group))}
            {const [last] = $derived(group.saves)}
            {const key = $derived(keyOf(group))}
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
                        ? ` · ${t.saves(group.saves.length)}`
                        : ""}
                    </span>
                  </button>
                  {@render back(last, titled(group))}
                </div>
                {#if opened.has(key)}
                  <ul aria-label={t.savesOf(titled(group))}>
                    {#each group.saves as save (save.version ?? "now")}
                      <li>{@render line(save, saved(save))}</li>
                    {/each}
                    {#if group.before}
                      <li>
                        {@render line(
                          group.before,
                          t.before(saved(group.before)),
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
            {t.more}
          </Button>
        {/if}
      {:else}
        <p>{t.none}</p>
      {/if}
    {:else if history?.previous}
      <p>
        {t.replacedAt(formats.date(history.previous.replaced_at))} · {formats.size(
          history.previous.size,
        )}
      </p>
      <p>{t.keptOne}</p>
      <Button
        onclick={() => {
          ask();
        }}
        disabled={busy}
      >
        {undo ? t.restore.undo : t.restore.previous}
      </Button>
    {:else if history}
      <p>{t.noPrevious}</p>
    {/if}
    {#if retry || (history && !history.previous && !history.items?.length)}
      <Button onclick={() => void load()}>{t.refresh}</Button>
    {/if}
  </section>
{:else if alone && loading}
  <Spinner label={t.loading} />
{:else if alone}
  <p>{t.nothing}</p>
{/if}

<Dialog bind:open {title}>
  {const version = $derived(chosen?.version)}
  {#if open && version !== undefined}
    {#await import("./SavedText.svelte") then { default: SavedText }}
      <SavedText {ctx} {id} {version} />
    {:catch}
      <p role="status">{t.text.unread}</p>
    {/await}
  {/if}
  <p>
    {about[0]} <strong>{name}</strong>{about[1]}
  </p>
  {#snippet actions()}
    <Button
      variant="quiet"
      disabled={busy}
      onclick={() => {
        open = false;
      }}
    >
      {chosen ? t.back : t.cancel}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void restore()}>
      {t.restore.action}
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
