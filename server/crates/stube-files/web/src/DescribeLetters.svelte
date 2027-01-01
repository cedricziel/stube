<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Spinner } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import { fileContent } from "./api.ts";
  import { memberPreviewOf } from "./open.ts";
  import {
    type Draft,
    type FilePaperwork,
    Overtaken,
    type Paperwork,
    draftOf,
    isEmpty,
    readPaperwork,
    refusal,
    replacePaperwork,
    valuesOf,
  } from "./paperwork.ts";
  import type { PaperworkFile } from "./paperwork-list.ts";
  import PaperworkFields from "./PaperworkFields.svelte";
  import { pictureOf } from "./previews.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { lettersTexts } from "./texts/letters.ts";
  import { paperworkTexts } from "./texts/paperwork.ts";

  /** Sender, date and amount of one letter after the other, from the list. */
  let {
    ctx,
    first,
    letterAfter,
    onsaved,
    onclose,
  }: {
    ctx: ModuleContext;
    first: PaperworkFile;
    /** The next letter without details below the one with `id`; undefined at the end. */
    letterAfter: (id: string) => Promise<PaperworkFile | undefined>;
    onsaved: (id: string, values: Paperwork) => void;
    /** Called with the letter that was open last. */
    onclose: (id: string) => void;
  } = $props();

  const words = paperworkTexts();
  const list = lettersTexts();
  const t = list.form;
  const { loading } = frameTexts();
  const gone = new AbortController();
  onDestroy(() => {
    gone.abort();
    for (const url of urls) URL.revokeObjectURL(url);
  });
  const signal = untrack(() => AbortSignal.any([ctx.signal, gone.signal]));
  const locale = untrack(() => ctx.session.locale);
  /** As much as the preview of a file reads. */
  const LARGEST = 64 * 1024 * 1024;
  /** The addresses of the pictures shown here. */
  const urls: string[] = [];

  const id = $props.id();
  let open = $state(true);
  let letter = $state.raw(untrack(() => first));
  /** The last letter was described. */
  let done = $state(false);
  let file = $state.raw<FilePaperwork>();
  let suggested = $state.raw<Draft>();
  let draft = $state<Draft>();
  /** What stood in the fields before anyone typed. */
  let start = $state.raw<Draft>();
  let busy = $state(false);
  let notice = $state("");
  /** Why there is no form. */
  let trouble = $state.raw<{
    readonly text: string;
    readonly again?: () => Promise<void>;
  }>();
  let asking = $state(false);
  /** Whether the letter itself is shown; it stays so for the next one. */
  let reading = $state(false);
  let box: HTMLElement | undefined = $state();
  let closing: HTMLElement | undefined = $state();
  /** For a screen reader, which hears only the field that has the focus. */
  let said = $state("");
  let width = $state(0);
  /** A phone shows the buttons below the letter only when the dialog fills the screen. */
  const filled = $derived(reading && draft !== undefined && width < 600);

  const values = $derived(draft && valuesOf(draft));
  const typed = $derived(
    draft !== undefined &&
      start !== undefined &&
      JSON.stringify(draft) !== JSON.stringify(start),
  );
  const look = $derived.by(() => {
    const kind = (letter.size ?? 0) <= LARGEST ? memberPreviewOf(letter) : null;
    return kind === "pdf" || kind === "image" || kind === "picture"
      ? kind
      : undefined;
  });

  /** Opens the form of `next`. False when there is nothing to add to it any more. */
  async function show(next: PaperworkFile): Promise<boolean> {
    const read = await readPaperwork(ctx.api, next.id, signal);
    if (read?.paperwork && !isEmpty(read.paperwork))
      onsaved(next.id, read.paperwork);
    if (!read?.can_edit || (read.paperwork && !isEmpty(read.paperwork)))
      return false;
    letter = next;
    file = read;
    suggested = read.suggested ? draftOf(read.suggested, locale) : undefined;
    draft = suggested ? { ...suggested } : draftOf(null, locale);
    start = { ...draft };
    trouble = undefined;
    notice = "";
    return true;
  }

  async function begin(): Promise<void> {
    trouble = undefined;
    try {
      if (!(await show(letter))) trouble = { text: t.refused };
      else await focus();
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      trouble = { text: t.unread, again: begin };
    }
  }
  void begin();

  async function focus(): Promise<void> {
    await tick();
    (done ? closing : box)
      ?.querySelector<HTMLElement>("input, button")
      ?.focus();
  }

  /** Goes on below `letter`, past letters that somebody else described or that are read only. */
  async function goOn(): Promise<void> {
    busy = true;
    draft = undefined;
    trouble = undefined;
    try {
      let at = letter.id;
      for (;;) {
        const next = await letterAfter(at);
        if (signal.aborted) return;
        if (!next) {
          done = true;
          said = t.savedLast;
          break;
        }
        if (await show(next)) {
          said = t.savedNext(next.name);
          break;
        }
        at = next.id;
      }
      // Fields that are locked take no focus.
      busy = false;
      await focus();
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      trouble = { text: t.nextFailed, again: goOn };
    } finally {
      busy = false;
    }
  }

  async function save(next: boolean): Promise<void> {
    if (!file || !values || isEmpty(values) || busy) return;
    busy = true;
    notice = "";
    try {
      file = await replacePaperwork(ctx.api, letter.id, file, values, signal);
      onsaved(letter.id, values);
      start = draft && { ...draft };
      if (next) await goOn();
      else open = false;
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof Overtaken) file = error.now;
      notice = refusal(error, locale, words.refused);
    } finally {
      busy = false;
    }
  }

  /** However the form was closed. What was typed stays here while the person is asked. */
  function closed(): void {
    if (typed) asking = true;
    else onclose(letter.id);
  }
  function keep(): void {
    asking = false;
    open = true;
  }

  /** The address of the picture; a browser draws few of the types that phones make. */
  async function pictureFor(
    file: PaperworkFile,
    made: boolean,
  ): Promise<string> {
    const picture = made
      ? await pictureOf(ctx.api, file, signal)
      : await (await fileContent(ctx.api, file.id, true, signal)).blob();
    if (!picture) throw new Error("No picture could be made");
    const url = URL.createObjectURL(picture);
    urls.push(url);
    return url;
  }
  async function bytesOf(id: string): Promise<ArrayBuffer> {
    return (await fileContent(ctx.api, id, true, signal)).arrayBuffer();
  }
</script>

<svelte:window bind:innerWidth={width} />
<Dialog
  bind:open
  title={done ? list.done.title : t.title}
  description={done ? t.last : letter.name}
  locked={busy}
  onclose={closed}
  fullscreen={filled}
  fill={filled}
>
  <div bind:this={box}>
    <p class="spoken" role="status">{said}</p>
    {#if trouble}
      <p role="alert">{trouble.text}</p>
      {#if trouble.again}<Button onclick={() => void trouble?.again?.()}>
          {list.tryAgain}
        </Button>{/if}
    {:else if draft}
      <form
        {id}
        onsubmit={(event) => {
          event.preventDefault();
          void save(true);
        }}
      >
        {#key letter.id}
          {#if look}
            <div class="show">
              <Button
                variant="quiet"
                size="sm"
                aria-expanded={reading}
                onclick={() => {
                  reading = !reading;
                }}
              >
                {reading ? t.hide : t.show}
              </Button>
            </div>
            {#if reading}
              <div class="paper">
                {#if look === "pdf"}
                  {#await Promise.all( [import("./PdfView.svelte"), bytesOf(letter.id)] )}
                    <Spinner label={t.opening} />
                  {:then [{ default: PdfView }, bytes]}
                    <PdfView {bytes} />
                  {:catch}
                    <p role="alert">{t.notShown}</p>
                  {/await}
                {:else}
                  {#await pictureFor(letter, look === "picture")}
                    <Spinner label={t.opening} />
                  {:then url}
                    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                    <div
                      class="picture"
                      role="region"
                      aria-label={t.picture}
                      tabindex="0"
                    >
                      <img src={url} alt={letter.name} />
                    </div>
                  {:catch}
                    <p role="alert">{t.notShown}</p>
                  {/await}
                {/if}
              </div>
            {/if}
          {/if}
          <PaperworkFields bind:draft {suggested} {locale} disabled={busy} />
        {/key}
        {#if notice}<p class="failure" role="alert">{notice}</p>{/if}
      </form>
    {:else if !done}
      <Spinner label={loading} />
    {/if}
  </div>
  {#snippet actions()}
    {#if done || trouble}
      <span bind:this={closing}>
        <Button
          variant="primary"
          onclick={() => {
            open = false;
          }}
        >
          {t.close}
        </Button>
      </span>
    {:else}
      <Button
        variant="quiet"
        disabled={busy}
        onclick={() => {
          open = false;
        }}
      >
        {words.cancel}
      </Button>
      <Button
        disabled={busy || !values || isEmpty(values)}
        onclick={() => void save(false)}
      >
        {words.details.save}
      </Button>
      <Button
        type="submit"
        form={id}
        variant="primary"
        loading={busy}
        disabled={!values || isEmpty(values)}
      >
        {t.next}
      </Button>
    {/if}
  {/snippet}
</Dialog>
{#if asking}
  <Dialog
    bind:open={
      () => true,
      (wanted) => {
        if (!wanted && asking) keep();
      }
    }
    title={t.sure}
    description={t.sureAbout(letter.name)}
  >
    {#snippet actions()}
      <Button onclick={keep}>{t.keep}</Button>
      <Button
        variant="danger"
        onclick={() => {
          asking = false;
          onclose(letter.id);
        }}
      >
        {t.leave}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  form {
    display: grid;
    gap: var(--space-3);
  }
  p {
    margin: 0;
  }
  .failure {
    color: var(--danger);
  }
  /* Its words stand above the fields, as the button has no visible edge. */
  .show {
    margin-inline-start: calc(-1 * var(--space-3));
  }
  .paper {
    display: grid;
    block-size: min(24rem, 40vh);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .picture {
    overflow: auto;
    background: var(--surface-sunken);
  }
  .picture img {
    display: block;
    inline-size: 100%;
  }
  .spoken {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
