<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import {
    type Draft,
    type FilePaperwork,
    Overtaken,
    type Paperwork,
    draftOf,
    fillPaperwork,
    isEmpty,
    readPaperwork,
    refusal,
    removePaperwork,
    replacePaperwork,
    sameValues,
    showAmount,
    showDay,
    valuesOf,
  } from "./paperwork.ts";
  import PaperworkFields from "./PaperworkFields.svelte";
  import { frameTexts } from "./texts/frame.ts";
  import { paperworkTexts } from "./texts/paperwork.ts";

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

  const t = paperworkTexts();
  const { unread } = frameTexts();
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
    try {
      file = await replacePaperwork(ctx.api, id, file, values, signal);
      close(t.details.saved);
      onchange();
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof Overtaken) file = error.now;
      notice = refusal(error, locale, t.refused);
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
      const last =
        (await readPaperwork(ctx.api, id, ctx.signal))?.paperwork ?? known;
      await removePaperwork(ctx.api, id);
      if (file) file = { ...file, paperwork: null };
      close(t.details.removed);
      await load();
      removed = last ?? undefined;
      onchange();
    } catch (error) {
      if (!signal.aborted) notice = refusal(error, locale, t.refused);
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
      close(!now ? t.details.gone : back ? t.details.undone : t.details.kept);
      onchange();
    } catch (error) {
      if (!signal.aborted) said = refusal(error, locale, t.refused);
    } finally {
      busy = false;
    }
  }
</script>

{#if shown}
  <section aria-label={t.title} bind:this={section}>
    {#if filled || draft}<h3>{t.title}</h3>{/if}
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
          <Button
            type="submit"
            variant="primary"
            loading={busy}
            disabled={!values || (!known && isEmpty(values))}
          >
            {t.details.save}
          </Button>
          <Button
            variant="quiet"
            disabled={busy}
            onclick={() => {
              close();
            }}
          >
            {t.cancel}
          </Button>
          {#if known}
            <Button
              variant="quiet"
              disabled={busy}
              onclick={() => void remove()}
            >
              {t.details.remove}
            </Button>
          {/if}
        </div>
      </form>
    {:else}
      {#if known && filled}
        <dl>
          {#if known.supplier}
            <dt>{t.fields.sender}</dt>
            <dd>{known.supplier}</dd>
          {/if}
          {#if known.document_date}
            <dt>{t.fields.date}</dt>
            <dd>{showDay(known.document_date, locale)}</dd>
          {/if}
          {#if known.amount_minor != null && known.currency}
            <dt>{t.fields.amount}</dt>
            <dd>{showAmount(known.amount_minor, known.currency, locale)}</dd>
          {/if}
        </dl>
      {/if}
      {#if file?.can_edit}
        <Button variant="quiet" onclick={edit}>
          {filled ? t.details.edit : t.details.add}
        </Button>
      {/if}
    {/if}
    <p class="said" role="status">{said}</p>
    {#if removed && !known && !draft}
      <Button variant="quiet" loading={busy} onclick={() => void undo()}>
        {t.details.undo}
      </Button>
    {/if}
  </section>
{:else if failed}
  <p role="status">{unread.paperwork}</p>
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
