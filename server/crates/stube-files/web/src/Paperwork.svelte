<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import { toProblem } from "./api.ts";
  import {
    type Draft,
    type FilePaperwork,
    type Paperwork,
    draftOf,
    fillPaperwork,
    isEmpty,
    readPaperwork,
    removePaperwork,
    sameValues,
    savePaperwork,
    showAmount,
    showDay,
    valuesOf,
  } from "./paperwork.ts";
  import PaperworkFields from "./PaperworkFields.svelte";

  /** Who sent a file, when and how much it is for, in Details. */
  let {
    ctx,
    id,
    version,
    onchange,
  }: {
    ctx: ModuleContext;
    id: string;
    /** The file's version in the list: another one means that it is time to look again. */
    version: number;
    onchange: () => void;
  } = $props();

  const gone = new AbortController();
  onDestroy(() => {
    gone.abort();
  });
  const signal = untrack(() => AbortSignal.any([ctx.signal, gone.signal]));
  const locale = untrack(() => ctx.session.locale);

  let file = $state.raw<FilePaperwork | null>(null);
  let failed = $state(false);
  let draft = $state<Draft>();
  /** What the server guessed from the words in the file, as it stands in the fields. */
  let suggested = $state.raw<Draft>();
  let busy = $state(false);
  let notice = $state("");
  let said = $state("");
  /** What **Remove from paperwork** took away; no version of the file keeps it. */
  let removed = $state.raw<Paperwork>();
  let section: HTMLElement | undefined = $state();

  async function load(): Promise<void> {
    try {
      const read = await readPaperwork(ctx.api, id, signal);
      failed = false;
      // An open form keeps the version it started from, so that nobody is overwritten unseen.
      if (!draft) file = read;
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      failed = true;
    }
  }
  $effect(() => {
    // Read again for every version of the file; they start at 1.
    if (version > 0) untrack(() => void load());
  });

  const known = $derived(file?.paperwork ?? null);
  const filled = $derived(known !== null && !isEmpty(known));
  const shown = $derived(filled || file?.can_edit === true);
  const sentence = (values: Paperwork | null | undefined): string => {
    const parts = [
      values?.supplier,
      values?.document_date ? showDay(values.document_date, locale) : null,
      values?.amount_minor != null && values.currency
        ? showAmount(values.amount_minor, values.currency, locale)
        : null,
    ].filter(Boolean);
    return parts.length > 0 ? parts.join(", ") : "nothing";
  };

  async function focus(selector: string): Promise<void> {
    await tick();
    section?.querySelector<HTMLElement>(selector)?.focus();
  }

  function edit(): void {
    const guess = filled ? null : file?.suggested;
    suggested = guess ? draftOf(guess, locale) : undefined;
    draft = suggested ? { ...suggested } : draftOf(known, locale);
    said = "";
    removed = undefined;
    void focus("input");
  }

  function close(message = ""): void {
    draft = undefined;
    notice = "";
    said = message;
    void focus("button");
  }

  const values = $derived(draft && valuesOf(draft));

  async function save(): Promise<void> {
    if (!file || !values || busy) return;
    busy = true;
    notice = "";
    const before = file.paperwork;
    try {
      file = await savePaperwork(ctx.api, id, file.etag, values).catch(async (error: unknown) => {
        if (toProblem(error).status !== 412) throw error;
        const now = await readPaperwork(ctx.api, id, signal);
        if (!now) throw error;
        // An earlier try of ours arrived and only its answer was lost.
        if (sameValues(now.paperwork, values)) return now;
        file = now;
        // Something else about the file changed, such as its name.
        if (sameValues(now.paperwork, before)) return savePaperwork(ctx.api, id, now.etag, values);
        throw new Overtaken();
      });
      close("Saved.");
      onchange();
    } catch (error) {
      if (signal.aborted) return;
      notice =
        error instanceof Overtaken
          ? `Someone else changed this meanwhile. It now says: ${sentence(file.paperwork)}. Save again to replace it with yours.`
          : refusal(error);
    } finally {
      busy = false;
    }
  }

  async function remove(): Promise<void> {
    if (busy) return;
    busy = true;
    notice = "";
    try {
      // Someone may have changed them since they were read here.
      // Not `signal`: closing the details must not keep them.
      const last = (await readPaperwork(ctx.api, id, ctx.signal))?.paperwork ?? known;
      await removePaperwork(ctx.api, id);
      if (file) file = { ...file, paperwork: null };
      close("Removed. The file is still here.");
      await load();
      removed = last ?? undefined;
      onchange();
    } catch (error) {
      if (!signal.aborted) notice = refusal(error);
    } finally {
      busy = false;
    }
  }

  async function undo(): Promise<void> {
    if (!removed || busy) return;
    busy = true;
    try {
      const now = await fillPaperwork(ctx.api, id, removed, signal);
      const back = sameValues(now?.paperwork, removed);
      if (now) file = now;
      removed = undefined;
      close(
        !now
          ? "This file is no longer available."
          : back
            ? "Undone."
            : "Someone else added values meanwhile. They were kept.",
      );
      onchange();
    } catch (error) {
      if (!signal.aborted) said = refusal(error);
    } finally {
      busy = false;
    }
  }

  class Overtaken extends Error {}

  function refusal(error: unknown): string {
    const { status, title } = toProblem(error);
    if (status === 403) return "You can no longer change this file. Nothing was saved.";
    if (status === 404) return "This file is no longer available. Nothing was saved.";
    return status === 503 ? "Could not confirm that it was saved. Try again." : title;
  }
</script>

{#if shown}
  <section aria-label="Paperwork" bind:this={section}>
    {#if filled || draft}<h3>Paperwork</h3>{/if}
    {#if draft}
      <form
        onsubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <PaperworkFields bind:draft {suggested} {locale} disabled={busy} />
        {#if notice}<p class="failure" role="alert">{notice}</p>{/if}
        <div class="actions">
          <Button type="submit" variant="primary" loading={busy} disabled={!values || (!known && isEmpty(values))}>
            Save
          </Button>
          <Button
            variant="quiet"
            disabled={busy}
            onclick={() => {
              close();
            }}
          >
            Cancel
          </Button>
          {#if known}
            <Button variant="quiet" disabled={busy} onclick={() => void remove()}>
              Remove from paperwork
            </Button>
          {/if}
        </div>
      </form>
    {:else}
      {#if known && filled}
        <dl>
          {#if known.supplier}
            <dt>Sender</dt>
            <dd>{known.supplier}</dd>
          {/if}
          {#if known.document_date}
            <dt>Date on it</dt>
            <dd>{showDay(known.document_date, locale)}</dd>
          {/if}
          {#if known.amount_minor != null && known.currency}
            <dt>Amount</dt>
            <dd>{showAmount(known.amount_minor, known.currency, locale)}</dd>
          {/if}
        </dl>
      {/if}
      {#if file?.can_edit}
        <Button variant="quiet" onclick={edit}>
          {filled ? "Edit" : "Add sender, date and amount"}
        </Button>
      {/if}
    {/if}
    <p class="said" role="status">{said}</p>
    {#if removed && !known && !draft}
      <Button variant="quiet" loading={busy} onclick={() => void undo()}>Undo</Button>
    {/if}
  </section>
{:else if failed}
  <p role="status">Could not load sender, date and amount.</p>
{/if}

<style>
  section,
  form {
    display: grid;
    gap: var(--space-3);
  }
  section {
    margin-block-start: var(--space-4);
    justify-items: start;
  }
  form {
    inline-size: 100%;
  }
  h3 {
    margin: 0;
    font: var(--type-label);
  }
  p {
    margin: 0;
  }
  .failure {
    color: var(--danger);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }
  dt {
    color: var(--ink-muted);
    font: var(--type-label);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
