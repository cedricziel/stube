<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { deviceDraft, type Note } from "./device-draft.ts";

  let {
    ctx,
    parent,
    name,
    text,
    busy = $bindable(),
    restore,
  }: {
    ctx: ModuleContext;
    parent: string;
    name: string;
    text: string;
    busy: boolean;
    restore: (note: Note) => void;
  } = $props();

  let draft = $state.raw<Awaited<ReturnType<typeof deviceDraft>>>();
  let saved = $state(false);
  let phrase = $state("");
  let keeping = $state(false);
  let removing = $state(false);
  let error = $state("");
  let status = $state("");
  const leave = new AbortController();
  onMount(() => {
    void deviceDraft(ctx, parent, leave.signal)
      .then((result) => {
        draft = result;
        saved = result.saved !== null;
      })
      .catch(() => {
        error = "Device storage unavailable.";
      });
    return () => {
      leave.abort();
      busy = false;
    };
  });

  async function change() {
    if (!draft || busy) return;
    busy = true;
    error = status = "";
    try {
      if (removing) {
        await draft.remove();
        status = "Locked copy removed.";
      } else if (saved) {
        const note = await draft.unlock(phrase);
        if (!name && !leave.signal.aborted && !ctx.signal.aborted)
          restore(note);
      } else {
        await draft.save({ name, text }, phrase);
        status = "Locked copy saved on this device.";
      }
      saved = draft.saved !== null;
      keeping = removing = false;
    } catch {
      error =
        saved && !removing
          ? "Could not unlock this draft. Check your passphrase and folder."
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
    {#if saved && name}
      <p>
        This folder has a locked copy. Editing or discarding this draft leaves
        that copy unchanged.
      </p>
    {:else if saved || keeping}
      <TextField
        type="password"
        autocomplete="off"
        label="Draft passphrase"
        bind:value={phrase}
        disabled={busy}
        description={saved
          ? "Unlock the copy for this folder."
          : "Use a long, unique passphrase. It cannot be reset. Only the current note is saved, without the map."}
      />
      <Button disabled={busy || !phrase.trim()} onclick={change}>
        {saved ? "Unlock draft" : "Lock draft"}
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
    {#if saved}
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
{#if status}<p role="status">{status}</p>{/if}
{#if error}<p role="alert">{error}</p>{/if}
