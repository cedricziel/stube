<script lang="ts">
  import { type ModuleContext, type ProblemError } from "@stube/sdk";
  import { Button, Dialog, IconButton, ProblemView, Spinner, TextField } from "@stube/ui";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import {
    type FileNode,
    type Space,
    childrenNamed,
    createFolder,
    existingFolder,
    getNode,
    getPath,
    toProblem,
  } from "./api.ts";
  import FolderPicker from "./FolderPicker.svelte";
  import { BYTE_LIMIT, PAGE_LIMIT, type Page, letterPdf, readPages } from "./letter-pdf.ts";
  import { cannotAdd, refusedToAdd } from "./moves.ts";
  import {
    type Paperwork,
    draftOf,
    fillPaperwork,
    isEmpty,
    noteLetter,
    sameValues,
    valuesOf,
  } from "./paperwork.ts";
  import PaperworkFields from "./PaperworkFields.svelte";
  import { frameTexts } from "./texts/frame.ts";
  import { NOTHING_SHARED, SharedColumn, type SharedColumnState } from "./shared-column.ts";
  import { uploads } from "./upload.ts";

  let {
    ctx,
    readSpaces,
    labelOf,
    showHidden,
    uploadSource,
    onfolder,
    onclose,
  }: {
    ctx: ModuleContext;
    readSpaces: () => Promise<readonly Space[]>;
    labelOf: (node: FileNode) => string;
    showHidden: boolean;
    uploadSource: symbol;
    /** Called with the folder that a new folder was made in. */
    onfolder: (parent: string) => void;
    onclose: () => void;
  } = $props();

  /** The folder proposed until the person picks another. */
  const PAPERWORK = "Paperwork";

  let open = $state(true);
  const gone = new AbortController();
  const signal = untrack(() => AbortSignal.any([ctx.signal, gone.signal]));

  let pages = $state.raw<readonly (Page & { readonly url: string })[]>([]);
  /** A PDF from a scanner or another app, uploaded as it is. */
  let pdf = $state.raw<File>();
  let reading = $state(false);
  let busy = $state(false);
  /** What needs attention, and what changed out of sight. */
  let notice = $state("");
  let said = $state("");
  let name = $state(
    untrack(() => {
      // The day on the person's calendar, as 2026-12-28.
      const day = new Intl.DateTimeFormat("sv-SE", { timeZone: ctx.session.timeZone });
      return `Letter ${day.format(new Date())}.pdf`;
    }),
  );
  let draft = $state(untrack(() => draftOf(null, ctx.session.locale)));
  const values = $derived(valuesOf(draft));
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLElement | undefined = $state();

  let spaces = $state.raw<readonly Space[]>([]);
  let path = $state.raw<readonly FileNode[] | null>(null);
  /** The folder is still to be made in the last folder of `path`, at the first letter. */
  let create = $state(false);
  let found = $state.raw<"loading" | "ready" | { readonly failed: ProblemError }>("loading");
  let picking = $state(false);
  let listingFailed = $state(false);
  let canAdd = $state<boolean | undefined>();
  const w = frameTexts();
  let sharing = $state.raw<SharedColumnState>(NOTHING_SHARED);
  const column = untrack(
    () =>
      new SharedColumn(ctx, w.sharing, (state) => {
        sharing = state;
      }),
  );

  onDestroy(() => {
    gone.abort();
    column.close();
    for (const { url } of pages) URL.revokeObjectURL(url);
  });

  const target = $derived(path?.at(-1));
  const label = $derived(create ? PAPERWORK : target ? labelOf(target) : "");
  const where = $derived([...(path ?? []).map(labelOf), ...(create ? [PAPERWORK] : [])].join(" / "));
  const who = $derived(
    sharing.line ||
      (sharing.column ? "Only you can see what's in here" : "Not known yet who can see what's in here"),
  );
  $effect(() => {
    const trail = path;
    const space = spaces.find((s) => s.root === trail?.[0]?.id);
    untrack(() => {
      if (trail) column.open(trail, space);
    });
  });

  const remembered = untrack(
    () => `stube.files.paperwork.${JSON.stringify([ctx.session.accountId, ctx.session.householdId])}`,
  );

  /** The folder used last on this device, with the folders above it; null when it is gone. */
  async function lastFolder(): Promise<FileNode[] | null> {
    const id = localStorage.getItem(remembered);
    if (!id) return null;
    try {
      const [node, above] = await Promise.all([
        getNode(ctx.api, id, signal),
        getPath(ctx.api, id, signal),
      ]);
      const trail = [...above, node];
      return spaces.some((s) => s.root === trail[0]?.id) ? trail : null;
    } catch (error) {
      if (toProblem(error).status === 404) return null;
      throw error;
    }
  }

  async function findFolder(): Promise<void> {
    found = "loading";
    try {
      spaces = await readSpaces();
      const last = await lastFolder();
      const home = spaces.find((s) => s.kind === "home");
      if (last) path = last;
      else if (home) {
        const [root, items] = await Promise.all([
          getNode(ctx.api, home.root, signal),
          childrenNamed(ctx.api, home.root, PAPERWORK, signal),
        ]);
        const folder = items.find((node) => node.kind === "folder" && node.name === PAPERWORK);
        path = folder ? [root, folder] : [root];
        create = !folder;
      } else picking = true;
      found = "ready";
    } catch (error) {
      if (!signal.aborted) found = { failed: toProblem(error) };
    }
  }
  onMount(() => void findFolder());

  const isPdf = (file: File): boolean => file.type === "application/pdf" || /\.pdf$/i.test(file.name);

  async function choose(files: readonly File[]): Promise<void> {
    notice = "";
    const document = files.find(isPdf);
    if (document) {
      if (files.length > 1 || pages.length > 0) {
        notice = "A PDF is a letter of its own. Add it alone, without pictures or another PDF.";
        return;
      }
      pdf = document;
      name = document.name;
      return;
    }
    const room = PAGE_LIMIT - pages.length;
    reading = true;
    const { pages: read, unread } = await readPages(files.slice(0, room));
    reading = false;
    if (signal.aborted) return;
    pages = [...pages, ...read.map((page) => ({ ...page, url: URL.createObjectURL(page.file) }))];
    const problems = [
      ...unread.map((file) => `${file} is not a picture this device can show, so it was left out.`),
      ...(files.length > room
        ? [`A letter has at most ${String(PAGE_LIMIT)} pages. The pictures after that were left out.`]
        : []),
    ];
    notice = problems.join(" ");
    said = `The letter has ${pageCount(pages.length)}.`;
  }

  const pageCount = (n: number): string => `${String(n)} ${n === 1 ? "page" : "pages"}`;

  /** Focuses `action` of page `at`, or the way to add one when no such page is left. */
  async function focus(at: number, action: string): Promise<void> {
    await tick();
    const row = list?.children[at];
    const button =
      row?.querySelector<HTMLElement>(`[data-action="${action}"]:not(:disabled)`) ??
      row?.querySelector<HTMLElement>("button:not(:disabled)") ??
      input?.parentElement?.querySelector<HTMLElement>("button");
    button?.focus();
  }

  function move(at: number, by: 1 | -1): void {
    const next = [...pages];
    const [page] = next.splice(at, 1);
    if (!page) return;
    next.splice(at + by, 0, page);
    pages = next;
    said = `Page ${String(at + 1)} is now page ${String(at + by + 1)}.`;
    void focus(at + by, by === 1 ? "down" : "up");
  }

  function remove(at: number): void {
    const page = pages[at];
    if (!page) return;
    URL.revokeObjectURL(page.url);
    pages = pages.filter((other) => other !== page);
    said = `Page ${String(at + 1)} was removed. The letter has ${pageCount(pages.length)}.`;
    void focus(Math.min(at, pages.length - 1), "remove");
  }

  const nameError = $derived(
    name.trim() === ""
      ? "Enter a name."
      : /[/\\]/.test(name)
        ? "A name can't contain / or \\."
        : undefined,
  );
  const bytes = $derived(pages.reduce((sum, page) => sum + page.jpeg.size, 0));
  const reason = $derived.by((): string | undefined => {
    if (!target) return "Choose a folder.";
    if (picking && listingFailed) return `${label} could not be opened.`;
    return cannotAdd(target, labelOf(target), w.refused, picking ? canAdd : undefined);
  });
  const ready = $derived(
    (pdf !== undefined || pages.length > 0) &&
      !reading &&
      found === "ready" &&
      reason === undefined &&
      nameError === undefined &&
      values !== undefined &&
      bytes <= BYTE_LIMIT,
  );

  /** The folder the letter goes to; undefined, with a notice, when the person has to look again. */
  async function folder(parent: FileNode): Promise<string | undefined> {
    const refused = await refusedToAdd(ctx.api, parent, labelOf(parent), signal, w.refused);
    if (refused !== undefined) {
      notice = refused;
      return undefined;
    }
    if (!create) return parent.id;
    try {
      const made = await createFolder(ctx.api, parent.id, PAPERWORK, signal);
      onfolder(parent.id);
      return made;
    } catch (error) {
      const there = existingFolder(error);
      if (!there) {
        notice = `The folder ${PAPERWORK} could not be made: ${toProblem(error).title}`;
        return undefined;
      }
      // Made meanwhile, and perhaps shared: who can see it has to be on the page first.
      path = [parent, await getNode(ctx.api, there, signal)];
      create = false;
      notice = `There is a folder ${PAPERWORK} already. Check who can see it, then add the letter again.`;
      return undefined;
    }
  }

  /** Marks the letter as paperwork, with what was typed. The letter is kept in any case. */
  async function note(letter: FileNode, parent: string, noted: Paperwork): Promise<void> {
    try {
      await noteLetter(ctx.api, letter, noted);
      onfolder(parent);
    } catch (error) {
      notNoted(error, letter, parent, noted);
    }
  }

  function notNoted(error: unknown, letter: FileNode, parent: string, noted: Paperwork): void {
    if (ctx.signal.aborted) return;
    console.error(error);
    // The apps show no action with a message, so it names the other way too.
    const missing = isEmpty(noted)
      ? "not marked as paperwork yet. Add a sender, date or amount in Details."
      : "not its sender, date and amount. Add them in Details.";
    ctx.toast(`${letter.name} is saved, but ${missing}`, {
      kind: "error",
      action: { label: "Try again", run: () => void noteAgain(letter, parent, noted) },
    });
  }

  async function noteAgain(letter: FileNode, parent: string, noted: Paperwork): Promise<void> {
    const { name } = letter;
    try {
      const now = await fillPaperwork(ctx.api, letter.id, noted, ctx.signal);
      if (!now) {
        ctx.toast(`${name} is no longer available.`, { kind: "error" });
        return;
      }
      onfolder(parent);
      if (now.paperwork && !sameValues(now.paperwork, noted))
        ctx.toast(`${name} has other values already. They were kept.`, { kind: "info" });
      else
        ctx.toast(
          isEmpty(noted) ? `${name} is marked as paperwork.` : `Sender, date and amount of ${name} are saved.`,
          { kind: "success" },
        );
    } catch (error) {
      notNoted(error, letter, parent, noted);
    }
  }

  async function add(): Promise<void> {
    if (!ready || busy || !target || !values) return;
    const noted = values;
    busy = true;
    notice = "";
    try {
      const parent = await folder(target);
      if (parent === undefined || signal.aborted) return;
      const typed = name.trim();
      const file = new File([pdf ?? letterPdf(pages)], /\.pdf$/i.test(typed) ? typed : `${typed}.pdf`, {
        type: "application/pdf",
        ...(pdf ? { lastModified: pdf.lastModified } : {}),
      });
      const place = where;
      uploads.add([{ file, parent }], uploadSource, (saved) => {
        void note(saved, parent, noted);
        // Files says it itself when the letter got another name.
        if (saved.name === file.name && !ctx.signal.aborted)
          ctx.toast(`${file.name} is in ${place}.`, { kind: "success" });
      });
      localStorage.setItem(remembered, parent);
      open = false;
    } catch (error) {
      if (!signal.aborted) notice = toProblem(error).title;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open title="Add paperwork" {onclose}>
  <div class="letter">
    {#if pdf}
      <p class="file">
        <span class="name">{pdf.name}</span>
        <Button
          variant="quiet"
          size="sm"
          disabled={busy}
          onclick={() => {
            pdf = undefined;
            void focus(0, "");
          }}
        >
          Remove
        </Button>
      </p>
    {:else}
      <p class="note">
        Photograph each page of a letter, or choose a PDF from a scanner. The photos become one PDF
        without place and camera data. The photos themselves are not changed or deleted.
      </p>
      {#if pages.length > 0}
        <ol class="pages" aria-label="Pages" bind:this={list}>
          {#each pages as page, i (page)}
            {@const n = String(i + 1)}
            <li>
              <img src={page.url} alt="" />
              <span class="name">Page {n}</span>
              <IconButton
                label={`Move page ${n} up`}
                icon="chevron-up"
                data-action="up"
                disabled={i === 0 || busy}
                onclick={() => {
                  move(i, -1);
                }}
              />
              <IconButton
                label={`Move page ${n} down`}
                icon="chevron-down"
                data-action="down"
                disabled={i === pages.length - 1 || busy}
                onclick={() => {
                  move(i, 1);
                }}
              />
              <IconButton
                label={`Remove page ${n}`}
                icon="trash"
                data-action="remove"
                disabled={busy}
                onclick={() => {
                  remove(i);
                }}
              />
            </li>
          {/each}
        </ol>
      {/if}
    {/if}
    <div class="choose" hidden={pdf !== undefined}>
      <Button
        disabled={busy || pages.length >= PAGE_LIMIT}
        loading={reading}
        onclick={() => input?.click()}
      >
        {pages.length > 0 ? "Add pages" : "Choose photos or a PDF"}
      </Button>
      <input
        bind:this={input}
        type="file"
        accept="image/*,application/pdf"
        multiple
        hidden
        onchange={(event: Event & { currentTarget: HTMLInputElement }) => {
          const files = [...(event.currentTarget.files ?? [])];
          event.currentTarget.value = "";
          if (files.length > 0) void choose(files);
        }}
      />
    </div>
    <p class="said" role="status">{said}</p>
    {#if bytes > BYTE_LIMIT}
      <p class="failure" role="alert">
        These photos are over 100 MiB together. Remove some pages and add them as a second letter.
      </p>
    {/if}

    <TextField label="Name" bind:value={name} error={nameError} disabled={busy} />
    <fieldset>
      <legend>Optional. Search finds the letter by these too.</legend>
      <PaperworkFields bind:draft locale={ctx.session.locale} disabled={busy} />
    </fieldset>

    {#if found === "loading"}
      <Spinner label="Finding the folder" />
    {:else if typeof found === "object"}
      <ProblemView problem={found.failed} onretry={() => void findFolder()} />
    {:else}
      {#if picking}
        <FolderPicker
          api={ctx.api}
          {signal}
          {spaces}
          {labelOf}
          {showHidden}
          bind:path={() => path, (next) => {
            path = next;
            create = false;
            notice = "";
          }}
          bind:listingFailed
          bind:canAdd
          {busy}
          {reason}
        />
        {#if path}<p class="note" role="status">{who}</p>{/if}
      {:else}
        <div class="folder">
          <p class="where">
            <span class="note">Folder</span> <strong>{where}</strong>
            <span class="note" role="status">{who}</span>
          </p>
          <Button
            variant="quiet"
            size="sm"
            disabled={busy}
            onclick={() => {
              picking = true;
            }}
          >
            Choose another folder
          </Button>
        </div>
        {#if reason}<p class="failure">{reason}</p>{/if}
      {/if}
    {/if}
    {#if notice}<p class="failure" role="alert">{notice}</p>{/if}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button variant="primary" disabled={!ready} loading={busy} onclick={() => void add()}>
      Add letter
    </Button>
  {/snippet}
</Dialog>

<style>
  .letter {
    display: grid;
    gap: var(--space-4);
  }
  p {
    margin: 0;
  }
  fieldset {
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
    margin-block-end: var(--space-2);
  }
  .note,
  legend {
    color: var(--ink-muted);
  }
  .failure {
    color: var(--danger);
  }
  .pages {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .pages li,
  .file,
  .folder {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .folder {
    flex-wrap: wrap;
    justify-content: space-between;
  }
  .pages img {
    inline-size: var(--space-12);
    block-size: var(--space-16);
    border-radius: var(--radius-xs);
    background: var(--surface-sunken);
    object-fit: contain;
  }
  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .where {
    display: grid;
    overflow-wrap: anywhere;
  }
  /* Spoken only: the pages themselves show it. */
  .said {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
