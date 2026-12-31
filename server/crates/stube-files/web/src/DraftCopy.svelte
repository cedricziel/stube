<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { deviceDraft, type Note, type Snapshot } from "./device-draft.ts";
  import type { Base } from "./note-save.ts";
  import { editorTexts } from "./texts/editor.ts";

  let {
    ctx,
    parent,
    name,
    text,
    base,
    busy = $bindable(),
    snapshot = $bindable(),
    restore,
  }: {
    ctx: ModuleContext;
    parent: string;
    name: string;
    text: string;
    base: Base | undefined;
    busy: boolean;
    snapshot: Snapshot | undefined;
    restore: (note: Note) => void;
  } = $props();

  const t = editorTexts().device;
  let draft = $state.raw<Awaited<ReturnType<typeof deviceDraft>>>();
  let saved = $state(false);
  let phrase = $state("");
  let keeping = $state(false);
  let removing = $state(false);
  let error = $state("");
  let removed = $state(false);
  function refresh() {
    if (draft && !draft.current()) {
      draft = undefined;
      phrase = "";
      snapshot = undefined;
      removed = false;
      error = t.changed;
    }
    return draft !== undefined;
  }
  const leave = new AbortController();
  onMount(() => {
    void deviceDraft(ctx, parent, leave.signal)
      .then((result) => {
        draft = result;
        if (snapshot?.copy !== result.saved) snapshot = undefined;
        saved = result.saved !== null;
      })
      .catch(() => {
        error = t.unavailable;
      });
    window.addEventListener("storage", refresh);
    window.addEventListener("stube-draft", refresh);
    return () => {
      window.removeEventListener("storage", refresh);
      window.removeEventListener("stube-draft", refresh);
      leave.abort();
      busy = false;
    };
  });

  async function change() {
    if (!draft || busy) return;
    busy = true;
    error = "";
    removed = false;
    try {
      if (removing) {
        await draft.remove();
        snapshot = undefined;
        removed = true;
      } else if (saved && !keeping) {
        const note = await draft.unlock(phrase);
        if (!name && !leave.signal.aborted && !ctx.signal.aborted) {
          if (draft.saved) snapshot = { text: note.text, copy: draft.saved };
          restore(note);
        }
      } else {
        const edited = text;
        const version = base && { base: { file: base.file, etag: base.etag } };
        await draft.save({ name, text, ...version }, phrase, saved);
        if (draft.saved) snapshot = { text: edited, copy: draft.saved };
      }
      saved = draft.saved !== null;
      keeping = removing = false;
    } catch {
      if (!refresh()) return;
      error =
        saved && !removing && !keeping
          ? t.notUnlocked
          : saved && keeping
            ? t.notReplaced
            : t.failed;
    } finally {
      phrase = "";
      busy = false;
    }
  }
</script>

{#if draft}
  {#if removing}
    <p>{t.removeSure}</p>
    <Button
      disabled={busy}
      onclick={() => {
        removing = false;
      }}
    >
      {t.cancel}
    </Button>
    <Button disabled={busy} variant="danger" onclick={change}>
      {t.removeYes}
    </Button>
  {:else}
    {#if saved && name && !keeping}
      <p>
        {t.other}
      </p>
      {#if snapshot !== undefined}
        <Button
          onclick={() => {
            keeping = true;
          }}
        >
          {t.update}
        </Button>
      {/if}
    {:else if saved || keeping}
      <TextField
        type="password"
        autocomplete="off"
        label={t.passphrase}
        bind:value={phrase}
        disabled={busy}
        description={saved && !keeping
          ? t.unlockAbout
          : t.lockAbout}
      />
      <Button disabled={busy || !phrase.trim()} onclick={change}>
        {saved
          ? keeping
            ? t.replace
            : t.unlock
          : t.lock}
      </Button>
    {:else if name}
      <Button
        onclick={() => {
          keeping = true;
        }}
      >
        {t.keep}
      </Button>
    {/if}
    {#if keeping}
      <Button
        disabled={busy}
        onclick={() => {
          phrase = "";
          keeping = false;
        }}
      >
        {t.cancel}
      </Button>
    {:else if saved}
      <Button
        variant="quiet"
        disabled={busy}
        onclick={() => {
          phrase = "";
          removing = true;
        }}
      >
        {t.remove}
      </Button>
    {/if}
  {/if}
{/if}
{#if busy}<p role="status">{t.working}</p>{/if}
{#if removed}<p role="status">{t.removed}</p>{/if}
{#if !error && draft && snapshot !== undefined}
  <p role="status">
    {text === snapshot.text
      ? t.saved
      : t.later}
  </p>
{/if}
{#if error}<p role="alert">{error}</p>{/if}
