<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, RadioGroup, Spinner } from "@stube/ui";
  import { onMount, tick } from "svelte";
  import {
    local,
    audience,
    nameOf,
    request,
    signedOut,
    type Book,
  } from "./api.ts";
  import Choose from "./Choose.svelte";
  import type { Result } from "./form.ts";
  import {
    LARGEST,
    reasonOf,
    refusals,
    type Note,
    type Report,
  } from "./import.ts";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    places,
    route,
    done,
  }: {
    ctx: ModuleContext;
    /** The address books of this person, their own first. */
    places: Book[];
    /** The route of this view. */
    route: string;
    /** `imported` names the address book that the contacts are in. */
    done: (result: Result, about?: ProblemError | { book: string }) => void;
  } = $props();
  const all = texts();
  const t = all.import;

  let chosen = $state<string>();
  const book = $derived(places.find(({ id }) => id === chosen) ?? places[0]);
  const name = $derived(book ? nameOf(book) : "");
  /** The bytes that the preview is about. The file itself may change before the import. */
  let file = $state.raw<{ name: string; bytes: Blob }>();
  let preview = $state.raw<Report>();
  let choice = $state<"keep" | "replace">("keep");
  let result = $state.raw<Report>();
  let checking = $state(false);
  let sending = $state(false);
  let failed = $state<string>();
  /** An import was sent and nobody knows how it ended. */
  let unknown = $state(false);
  let picker = $state<HTMLInputElement>();
  let heading = $state<HTMLElement>();
  let run = new AbortController();

  const different = $derived(preview?.counts.kept ?? 0);
  const replaced = $derived(choice === "replace" ? different : 0);
  const added = $derived(preview?.counts.added ?? 0);

  /** Nothing is lost here, except that a running import has no one to tell how it ended. */
  export function mayLeave() {
    return Promise.resolve(!sending);
  }
  const leave = () => {
    if (book && (result || unknown)) done("imported", { book: book.id });
    else done("closed");
  };

  onMount(() => {
    heading?.focus();
    const offs = [
      ctx.window.onBeforeClose(mayLeave),
      ctx.onRouteChange(({ path }) => {
        if (path === route) return;
        if (sending) ctx.navigate(route);
        else leave();
      }),
    ];
    return () => {
      for (const off of offs) off();
      run.abort();
    };
  });

  /** Sends the same bytes for the preview, for the import and for every other try. */
  async function send(query: Record<string, string>, signal?: AbortSignal) {
    if (!book || !file) throw new Error("nothing chosen");
    const id = local(book.id);
    const answer = await request(
      ctx,
      // eslint-disable-next-line stube/generated-client -- the body is a file, not JSON
      `/api/contacts/v1/books/${id}/import?${new URLSearchParams(query).toString()}`,
      {
        method: "POST",
        headers: { "Content-Type": "text/vcard" },
        body: file.bytes,
        ...(signal ? { signal } : {}),
      },
      200_000,
    );
    return (await answer.json()) as Report;
  }

  /** What to tell the person, or nothing when they may not see contacts any more. */
  function refusal(error: unknown, otherwise: string) {
    if (signedOut(error)) return t.signedOut;
    const problem = error instanceof ProblemError ? error : undefined;
    if (problem?.status === 403) {
      done("denied", problem);
      return;
    }
    return refusals(name)[problem?.status ?? 0] ?? otherwise;
  }

  async function check() {
    run.abort();
    const current = (run = new AbortController());
    preview = undefined;
    failed = undefined;
    unknown = false;
    if (!file) return;
    checking = true;
    try {
      const report = await send({ dry_run: "true" }, current.signal);
      if (!current.signal.aborted) preview = report;
    } catch (error) {
      if (current.signal.aborted || ctx.signal.aborted) return;
      failed = refusal(error, t.checkFailed);
    } finally {
      if (run === current) checking = false;
    }
  }

  async function choose() {
    const picked = picker?.files?.[0];
    if (!picked) return;
    run.abort();
    file = undefined;
    preview = undefined;
    choice = "keep";
    failed = undefined;
    try {
      if (picked.size > LARGEST) failed = refusals(name)[413];
      else
        file = {
          name: picked.name,
          bytes: new Blob([await picked.arrayBuffer()]),
        };
    } catch {
      failed = t.unreadable;
    } finally {
      // The same file can be chosen again.
      if (picker) picker.value = "";
    }
    if (file) await check();
  }

  async function add() {
    if (sending) return;
    sending = true;
    failed = undefined;
    try {
      result = await send(choice === "replace" ? { replace: "true" } : {});
      unknown = false;
      await tick();
      heading?.focus();
    } catch (error) {
      if (ctx.signal.aborted) return;
      // A refusal stores nothing. Without an answer it may all be there.
      unknown ||=
        !(error instanceof ProblemError) ||
        [502, 503, 504].includes(error.status);
      failed = refusal(error, unknown ? t.unknown : t.failed);
    } finally {
      sending = false;
    }
  }
</script>

{#snippet notes(title: string, listed: Note[], count: number)}
  {#if count}
    <details open={count <= 5}>
      <summary>{title}</summary>
      <ul>
        {#each listed as note (`${String(note.line)} ${note.reason}`)}
          <li>
            <bdi>{note.name || t.unnamed}</bdi>
            <span class="hint">
              {t.line(reasonOf(note), note.line)}
            </span>
          </li>
        {/each}
      </ul>
      {#if count > listed.length}
        <p class="hint">{t.andMore(count - listed.length)}</p>
      {/if}
    </details>
  {/if}
{/snippet}
{#snippet left(report: Report, was: boolean)}
  {const { left_out, filled, converted } = $derived(report.counts)}
  {@render notes(
    was ? t.leftOut(left_out) : t.willLeaveOut(left_out),
    report.left_out,
    left_out,
  )}
  {@render notes(t.filled(filled), report.filled, filled)}
  {#if converted}
    <p class="hint">
      {t.converted(converted)}
    </p>
  {/if}
{/snippet}

<section aria-labelledby="contacts-import-title">
  <h2 id="contacts-import-title" bind:this={heading} tabindex="-1">
    {result ? t.finished : t.title}
  </h2>
  {#if result}
    {const { added, unchanged, kept, replaced } = $derived(result.counts)}
    <p role="status">
      {t.result.all(added + unchanged + kept + replaced, name)}
    </p>
    <ul>
      <li>{t.result.added(added)}</li>
      {#if replaced}<li>{t.result.replaced(replaced)}</li>{/if}
      {#if unchanged}<li>{t.result.unchanged(unchanged)}</li>{/if}
      {#if kept}<li>{t.result.kept(kept)}</li>{/if}
    </ul>
    {@render left(result, true)}
  {:else}
    <p>
      {t.about}
    </p>
    <fieldset disabled={sending || unknown}>
      {#if places.length > 1}
        <Choose
          {places}
          disabled={sending || unknown}
          about={(place: Book) => audience(place, "contacts")}
          bind:value={() => book?.id ?? "", (id) => (chosen = id)}
          onchange={() => void check()}
        />
      {/if}
      <div class="file">
        <input
          bind:this={picker}
          type="file"
          accept=".vcf,text/vcard,text/x-vcard,text/directory"
          aria-label={t.file}
          hidden
          onchange={() => void choose()}
        />
        {#if file}<bdi>{file.name}</bdi>{/if}
        <Button
          variant={file ? "secondary" : "primary"}
          disabled={sending || unknown}
          onclick={() => picker?.click()}
        >
          {file ? t.chooseOther : t.choose}
        </Button>
      </div>
      {#if checking}
        <Spinner label={t.checking} />
      {:else if preview}
        {const { unchanged, left_out } = $derived(preview.counts)}
        <div class="preview">
          <p role="status">
            {#if added}
              {t.willAdd(added, name)}
            {:else if different || unchanged}
              {t.nothingNew}
            {:else}
              {t.nothingFits}
            {/if}
            {#if unchanged}{t.alreadyThere(unchanged)}{/if}
            {#if left_out}{t.cannotAdd(left_out)}{/if}
          </p>
          {#if different}
            <RadioGroup
              legend={t.different(different)}
              options={[
                {
                  value: "keep",
                  label: t.keep,
                  description: t.keepAbout,
                },
                {
                  value: "replace",
                  label: t.replace,
                  description: t.replaceAbout,
                },
              ]}
              bind:value={choice}
            />
            {@render notes(t.differentList, preview.different, different)}
          {/if}
          {@render left(preview, false)}
        </div>
      {/if}
    </fieldset>
  {/if}
  {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
  <div class="actions">
    {#if result}
      <Button variant="primary" onclick={leave}>{t.result.show}</Button>
    {:else}
      {#if preview && added + replaced > 0}
        <Button variant="primary" loading={sending} onclick={() => void add()}>
          {#if unknown && !sending}
            {all.tryAgain}
          {:else if !replaced}
            {t.add(added)}
          {:else if !added}
            {t.replaceSome(replaced)}
          {:else}
            {t.addAndReplace(added, replaced)}
          {/if}
        </Button>
      {:else if file && failed && !checking}
        <Button variant="primary" onclick={() => void check()}>
          {all.tryAgain}
        </Button>
      {/if}
      <Button disabled={sending} onclick={leave}>
        {unknown && !sending ? all.close : all.cancel}
      </Button>
      {#if book}
        <p class="hint audience"><b>{name}.</b> {audience(book, "contacts")}</p>
      {/if}
    {/if}
  </div>
</section>

<style>
  section {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 40rem;
    margin-inline: auto;
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  h2:focus {
    outline: none;
  }
  fieldset {
    display: grid;
    gap: var(--space-5);
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .file {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }
  bdi {
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .preview {
    display: grid;
    gap: var(--space-4);
  }
  ul {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding-inline-start: var(--space-5);
  }
  details ul {
    padding-block-start: var(--space-2);
  }
  summary {
    cursor: pointer;
  }
  summary:focus-visible {
    outline: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  li .hint {
    display: block;
  }
  .hint {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .failed {
    color: var(--danger);
  }
  .audience {
    flex: 1 1 14rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    /* In reach however long the lists are. The pane around has this padding. */
    position: sticky;
    inset-block-end: calc(-1 * var(--space-4));
    margin-block-end: calc(-1 * var(--space-4));
    padding-block: var(--space-3);
    border-block-start: 1px solid var(--line);
    background: var(--surface);
  }
</style>
