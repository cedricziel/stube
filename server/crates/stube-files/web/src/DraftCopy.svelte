<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { deviceDraft, type Note, type Snapshot } from "./device-draft.ts";
  import type { Base } from "./note-save.ts";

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
      error = "Device copy changed. Close and reopen the editor.";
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
        error = "Device storage unavailable.";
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
          ? "Could not unlock this draft. Check your passphrase and folder."
          : saved && keeping
            ? "Replacement failed. Your previous copy and passphrase are unchanged."
            : "Could not change the device copy. Check storage and reopen the editor.";
    } finally {
      phrase = "";
      busy = false;
    }
  }
</script>

{#if draft}
  {#if removing}
    <p>Remove the locked copy for this folder from this device?</p>
    <Button
      disabled={busy}
      onclick={() => {
        removing = false;
      }}
    >
      Cancel
    </Button>
    <Button disabled={busy} variant="danger" onclick={change}>
      Confirm removal
    </Button>
  {:else}
    {#if saved && name && !keeping}
      <p>
        This folder has a locked copy. Editing or discarding this draft leaves
        that copy unchanged.
      </p>
      {#if snapshot !== undefined}
        <Button
          onclick={() => {
            keeping = true;
          }}
        >
          Update locked copy
        </Button>
      {/if}
    {:else if saved || keeping}
      <TextField
        type="password"
        autocomplete="off"
        label="Draft passphrase"
        bind:value={phrase}
        disabled={busy}
        description={saved && !keeping
          ? "Unlock the copy for this folder."
          : "Use a long, unique passphrase. It cannot be reset. Only the current note is saved, without the map."}
      />
      <Button disabled={busy || !phrase.trim()} onclick={change}>
        {saved
          ? keeping
            ? "Confirm replacement"
            : "Unlock draft"
          : "Lock draft"}
      </Button>
    {:else if name}
      <Button
        onclick={() => {
          keeping = true;
        }}
      >
        Keep on device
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
        Cancel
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
        Remove locked copy
      </Button>
    {/if}
  {/if}
{/if}
{#if busy}<p role="status">Working on device copy…</p>{/if}
{#if removed}<p role="status">Locked copy removed.</p>{/if}
{#if !error && draft && snapshot !== undefined}
  <p role="status">
    {text === snapshot.text
      ? "Locked copy saved on this device."
      : "Later edits are unsaved."}
  </p>
{/if}
{#if error}<p role="alert">{error}</p>{/if}
