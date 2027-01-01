<script lang="ts">
  import { type ModuleContext, type ProblemError, fillRoute } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    ProblemView,
    ProgressBar,
    Spinner,
  } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    DEFAULT_SETTINGS,
    type FileNode,
    type Space,
    getNode,
    getSettings,
    listSpaces,
    toProblem,
  } from "./api.ts";
  import FolderPicker from "./FolderPicker.svelte";
  import { Formats } from "./format.ts";
  import { cannotAdd, refusedToAdd } from "./moves.ts";
  import {
    type SaveRow,
    type SharedItem,
    isClaim,
    rowsOf,
    sharedItems,
  } from "./share.ts";
  import { windowTexts } from "./texts/context.ts";
  import { filesTexts } from "./texts/files.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { handedTexts } from "./texts/handed.ts";
  import { claimEnded, uploads } from "./upload.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  const w = frameTexts();
  const { places } = filesTexts();
  const { save: t } = handedTexts();
  const uploadTexts = windowTexts()?.note.upload;

  const formats = untrack(
    () => new Formats(ctx.session.locale, ctx.session.timeZone),
  );
  const shared = untrack(() => sharedItems(ctx.intent));
  // A claim that already ended is not offered; the server decides the others on save.
  const ended = untrack(() => {
    const now = Date.now();
    return shared.items.filter((i) => isClaim(i) && claimEnded(i, now));
  });
  const usable = shared.items.filter((item) => !ended.includes(item));
  const skipped = [
    ...(ended.length > 0 ? [t.again(ended.length, "expired")] : []),
    ...(shared.unreadable > 0
      ? [t.again(shared.unreadable, "unreadable")]
      : []),
  ];

  // Uploads go through the window that opened last; they keep going once it closes.
  untrack(() => {
    uploads.attach({
      api: ctx.api,
      ...(uploadTexts ? { texts: uploadTexts } : {}),
      progress: (taskId, state) => {
        ctx.progress(taskId, state);
      },
    });
    ctx.window.setTitle(t.title);
  });

  let spaces = $state.raw<readonly Space[]>([]);
  let showHidden = $state(DEFAULT_SETTINGS.show_hidden);
  let spacesRead = $state.raw<
    "loading" | { readonly failed: ProblemError } | "ready"
  >("loading");
  let path = $state.raw<readonly FileNode[] | null>(null);
  let listingFailed = $state(false);
  let canAdd = $state<boolean | undefined>();
  let closed = false;
  let busy = $state(false);
  let notice = $state<string | undefined>();

  /** Files still to place: all of them, then those a refusal sent back to the picker. */
  let remaining = $state.raw<readonly SharedItem[]>(usable);
  let phase = $state<"choose" | "saving">("choose");
  /** The queue items of this attempt, with the file each carries. */
  let queued = $state.raw<ReadonlyMap<string, SharedItem>>(new Map());
  let cancelled = $state.raw<ReadonlySet<string>>(new Set());
  let savedTo = $state.raw<FileNode | undefined>();
  let rows = $state.raw<readonly SaveRow[]>([]);
  /** What earlier attempts saved, kept in view after "Choose another folder". */
  let earlier = $state.raw<readonly string[]>([]);

  const destination = $derived(path?.at(-1));
  const labelOf = (node: FileNode): string => {
    // The server calls the root of a person's own space "Home"; the space itself has no name.
    const space = spaces.find((s) => s.root === node.id);
    return space ? (space.name ?? places.home) : node.name || places.home;
  };

  async function readSpaces(): Promise<void> {
    spacesRead = "loading";
    try {
      const all = await listSpaces(ctx.api, ctx.signal);
      spaces = all;
      spacesRead = "ready";
      const home = all.find((s) => s.kind === "home");
      if (home && path === null)
        path = [await getNode(ctx.api, home.root, ctx.signal)];
    } catch (error) {
      if (ctx.signal.aborted) return;
      if (spaces.length === 0)
        spacesRead = { failed: toProblem(error, w.unread) };
      else spacesRead = "ready";
    }
  }
  untrack(() => {
    void readSpaces();
    void getSettings(ctx.api, ctx.signal).then(
      (prefs) => {
        showHidden = prefs.show_hidden;
      },
      () => undefined,
    );
  });

  // The queue reports every chunk; the rows are read again at most once a frame.
  $effect(() => {
    if (phase !== "saving") return;
    let frame = 0;
    const read = (): void => {
      frame = 0;
      rows = rowsOf(uploads.items, queued, cancelled);
    };
    read();
    const stop = uploads.subscribe(() => {
      frame ||= requestAnimationFrame(read);
    });
    return () => {
      stop();
      cancelAnimationFrame(frame);
    };
  });

  /** Why "Save here" is unavailable, or undefined. */
  const reason = $derived.by((): string | undefined => {
    if (!destination) return t.choose;
    if (listingFailed) return w.unopened(labelOf(destination));
    return cannotAdd(destination, labelOf(destination), w.refused, canAdd);
  });

  async function save(): Promise<void> {
    if (!destination || reason !== undefined || busy || phase !== "choose")
      return;
    const target = destination;
    const label = labelOf(target);
    busy = true;
    notice = undefined;
    const refused = await refusedToAdd(
      ctx.api,
      target,
      label,
      ctx.signal,
      w.refused,
    );
    busy = false;
    if (closed || ctx.signal.aborted) return;
    if (refused !== undefined) {
      notice = refused;
      return;
    }
    const items = remaining;
    const ids = uploads.add(
      items.map((item) =>
        isClaim(item)
          ? { claim: item, parent: target.id }
          : { file: item, parent: target.id },
      ),
    );
    queued = new Map(
      items.flatMap((item, i) => {
        const id = ids[i];
        return id === undefined ? [] : [[id, item] as const];
      }),
    );
    cancelled = new Set();
    savedTo = target;
    phase = "saving";
  }

  const active = (row: SaveRow): boolean =>
    row.state === "queued" || row.state === "uploading";
  const inFlight = $derived(rows.filter(active));
  const failed = $derived(rows.filter((row) => row.state === "failed"));
  /** Failed rows another folder or another try can still help; the others need a new share. */
  const retryable = $derived(failed.filter((row) => row.retryable));
  const saved = $derived(rows.filter((row) => row.state === "done"));

  function cancelRemaining(): void {
    const ids = rows.filter((row) => active(row) || row.state === "failed");
    cancelled = new Set([...cancelled, ...ids.map((row) => row.id)]);
    for (const row of ids) uploads.cancel(row.id);
  }

  /** Back to the picker with the files the server refused; the others stay saved. */
  function another(): void {
    if (savedTo && saved.length > 0)
      earlier = [...earlier, t.saved(saved.length, labelOf(savedTo))];
    const lost = failed.length - retryable.length;
    if (lost > 0) earlier = [...earlier, t.again(lost, "unsaved")];
    remaining = retryable.map((row) => row.item);
    cancelRemaining();
    rows = [];
    queued = new Map();
    phase = "choose";
  }

  const status = $derived.by((): string => {
    const where = savedTo ? labelOf(savedTo) : "";
    if (inFlight.length > 0) return t.saving(rows.length, where, saved.length);
    if (failed.length > 0) return t.failed(failed.length, where);
    if (saved.length === 0) return t.noneSaved;
    return t.saved(saved.length, where);
  });
</script>

<main class="save">
  <h1>{t.title}</h1>
  {#if shared.items.length === 0 && skipped.length === 0}
    <EmptyState icon="folder" title={t.nothing} description={t.nothingAbout}>
      {#snippet actions()}
        <Button
          variant="primary"
          onclick={() => {
            ctx.navigate("/");
          }}
        >
          {t.openFiles}
        </Button>
      {/snippet}
    </EmptyState>
  {:else if usable.length === 0}
    <EmptyState
      icon="folder"
      title={t.nothingLeft}
      description={skipped.join(" ")}
    >
      {#snippet actions()}
        <Button
          variant="primary"
          onclick={() => {
            ctx.navigate("/");
          }}
        >
          {t.openFiles}
        </Button>
      {/snippet}
    </EmptyState>
  {:else if phase === "choose"}
    <p class="what">
      {t.what(remaining.length, formats.list(remaining.map((f) => f.name)))}
    </p>
    {#each skipped as line (line)}
      <p class="note">{line}</p>
    {/each}
    {#each earlier as line (line)}
      <p class="note">{line}</p>
    {/each}
    {#if spacesRead === "loading"}
      <div class="center"><Spinner label={w.loading} /></div>
    {:else if typeof spacesRead === "object"}
      <ProblemView
        problem={spacesRead.failed}
        onretry={() => {
          void readSpaces();
        }}
      />
    {:else}
      <FolderPicker
        api={ctx.api}
        signal={ctx.signal}
        {spaces}
        {labelOf}
        {showHidden}
        bind:path={
          () => path,
          (next) => {
            path = next;
            notice = undefined;
          }
        }
        bind:listingFailed
        bind:canAdd
        {busy}
        {reason}
      />
    {/if}
    {#if notice}<p class="failure" role="alert">{notice}</p>{/if}
    <div class="actions">
      <Button
        variant="quiet"
        onclick={() => {
          closed = true;
          ctx.window.close();
        }}
      >
        {w.cancel}
      </Button>
      <Button
        variant="primary"
        disabled={reason !== undefined}
        loading={busy}
        onclick={() => {
          void save();
        }}
      >
        {t.here}
      </Button>
    </div>
  {:else}
    <p class="what" role="status">{status}</p>
    <ul class="rows">
      {#each rows as row (row.id)}
        <li>
          <span class="name">{row.item.name}</span>
          <span class="size">{formats.size(row.item.size)}</span>
          {#if row.state === "failed"}
            <span class="failure">{row.error}</span>
            {#if row.retryable}
              <Button
                variant="quiet"
                size="sm"
                aria-label={t.tryNamed(row.item.name)}
                onclick={() => {
                  uploads.retry(row.id);
                }}
              >
                {w.tryAgain}
              </Button>
            {/if}
          {:else if row.state === "done"}
            <span class="note">{t.done}</span>
          {:else if row.state === "cancelled"}
            <span class="note">{t.cancelled}</span>
          {:else}
            <ProgressBar
              label={t.uploaded(row.item.name)}
              value={row.item.size === 0 ? 1 : row.sent / row.item.size}
            />
          {/if}
        </li>
      {/each}
    </ul>
    <div class="actions">
      {#if inFlight.length > 0}
        <Button variant="quiet" onclick={cancelRemaining}>
          {t.cancelRest}
        </Button>
      {:else}
        {#if retryable.length > 0}
          <Button variant="quiet" onclick={another}>{t.another}</Button>
        {/if}
        <Button
          variant="quiet"
          onclick={() => {
            ctx.window.close();
          }}
        >
          {t.close}
        </Button>
        {#if savedTo && saved.length > 0 && retryable.length === 0}
          <Button
            variant="primary"
            onclick={() => {
              if (savedTo)
                ctx.navigate(fillRoute("/folder/{id}", { id: savedTo.id }));
            }}
          >
            {t.openFolder}
          </Button>
        {/if}
      {/if}
    </div>
  {/if}
</main>

<style>
  .save {
    display: grid;
    align-content: start;
    gap: var(--space-4);
    box-sizing: border-box;
    max-inline-size: 40rem;
    margin-inline: auto;
    padding: var(--space-4);
    color: var(--ink);
  }
  h1 {
    margin: 0;
    font: var(--type-title);
  }
  .what,
  .note {
    margin: 0;
  }
  .note,
  .size {
    color: var(--ink-muted);
  }
  .failure {
    margin: 0;
    color: var(--danger);
  }
  .center {
    display: grid;
    justify-items: center;
  }
  .rows {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rows li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-block-size: 2rem;
  }
  .rows li > :global([role="progressbar"]) {
    inline-size: clamp(6rem, 30%, 12rem);
  }
  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
  }
</style>
