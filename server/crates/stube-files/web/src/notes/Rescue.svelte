<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select } from "@stube/ui";
  import { saveCopy } from "../note-save.ts";
  import type { Notebook } from "./api.ts";
  import type { Draft } from "./desk.ts";
  import { noteTexts } from "../texts/note.ts";
  import { titleOf } from "./tree.ts";

  /** Gives a person their own text back whose note they cannot open any more. */
  let {
    ctx,
    draft,
    books,
    open = $bindable(),
    ondone,
  }: {
    ctx: ModuleContext;
    draft: Draft;
    /** The notebooks the person may write in. */
    books: readonly Notebook[];
    open: boolean;
    /** The text may leave the device: it is in the note `saved`, or the person gave it up. */
    ondone: (saved?: { readonly book: string; readonly note: string }) => void;
  } = $props();

  const n = noteTexts();
  const t = n.rescue;

  let chosen = $state<string>();
  const book = $derived(chosen ?? books.find((one) => one.own)?.id ?? books[0]?.id);
  let busy = $state(false);
  let failure = $state("");
  /** The person is asked whether the text may go. */
  let sure = $state(false);
  /** The question takes the place of the button that had the focus. */
  const focused = (actions: HTMLElement): void => {
    actions.querySelector("button")?.focus();
  };

  async function copy(): Promise<void> {
    failure = "";
    try {
      await navigator.clipboard.writeText(draft.text);
    } catch {
      failure = t.notCopied;
      return;
    }
    ctx.toast(t.copied);
  }

  async function save(): Promise<void> {
    const parent = book;
    if (parent === undefined || busy) return;
    busy = true;
    failure = "";
    const { written, message, unsure, alone } = await saveCopy(
      ctx.api,
      { parent, name: draft.name, text: draft.text },
      n,
    );
    busy = false;
    if (written?.copy) ondone({ book: parent, note: written.copy });
    else if (alone) failure = t.noNotes;
    else failure = unsure ? t.unsure : message;
  }
</script>

<Dialog
  bind:open
  onclose={() => (sure = false)}
  title={t.title}
  description={t.about(titleOf(draft.name))}
>
  <div class="rescue">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0" role="region" aria-label={t.text}>{draft.text}</pre>
    {#if books.length}
      <Select
        label={t.notebook}
        options={books.map(({ id, name }) => ({ value: id, label: name }))}
        bind:value={() => book, (id) => (chosen = id)}
        disabled={busy}
      />
    {/if}
    {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
    {#if sure}<p role="alert">{t.sure}</p>{/if}
  </div>
  {#snippet actions()}
    {#if sure}
      <div class="sure" {@attach focused}>
        <Button variant="quiet" onclick={() => (sure = false)}>{t.cancel}</Button>
        <Button variant="danger" onclick={() => { ondone(); }}>{t.delete}</Button>
      </div>
    {:else}
      <Button variant="quiet" disabled={busy} onclick={() => (open = false)}>{t.later}</Button>
      <Button variant="quiet" disabled={busy} onclick={() => (sure = true)}>{t.remove}</Button>
      <Button disabled={busy} onclick={() => void copy()}>{t.copy}</Button>
      <Button variant="primary" disabled={book === undefined} loading={busy} onclick={() => void save()}>
        {t.save}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .rescue {
    display: grid;
    gap: var(--space-3);
  }
  pre {
    max-block-size: 40vh;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    font: var(--type-body);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  pre:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  p {
    margin: 0;
  }
  .failure {
    color: var(--danger);
  }
  .sure {
    display: flex;
    gap: var(--space-2);
  }
</style>
