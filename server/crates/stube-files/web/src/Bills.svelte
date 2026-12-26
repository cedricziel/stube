<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import ImportBill from "./ImportBill.svelte";
  import { findBills, exportBill, type Match } from "./bills.ts";

  let { ctx, onclose }: { ctx: ModuleContext; onclose: () => void } = $props();
  let open = $state(true);
  let key = $state<File>();
  let importing = $state(false);
  let saved = $state("");
  let phrase = $state("");
  let result = $state.raw<Awaited<ReturnType<typeof findBills>>>();
  let busy = $state(false);
  let error = $state("");
  const leave = new AbortController();
  const signal = untrack(() => AbortSignal.any([ctx.signal, leave.signal]));
  onDestroy(() => {
    leave.abort();
  });
  signal.addEventListener(
    "abort",
    () => {
      open = false;
    },
    { once: true },
  );

  function clear() {
    result = undefined;
    error = "";
  }
  async function run(match?: Match) {
    if (!key || busy || !phrase.trim()) return;
    busy = true;
    try {
      if (match) await exportBill(ctx, key, match, signal);
      else {
        clear();
        result = await findBills(ctx, key, phrase, signal);
      }
    } catch {
      result = undefined;
      error = "Could not read the bill. Check your key and Home access.";
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open title="Private bills" {onclose}>
  <div class="bills">
    Keep bill text on this device. Only choose a dedicated age key if you trust
    this Stube installation.
    <label>
      Bill key
      <input
        type="file"
        disabled={busy || importing}
        onchange={(event) => {
          clear();
          saved = "";
          key = event.currentTarget.files?.[0];
        }}
      />
    </label>
    {#if importing && key}
      <ImportBill
        {ctx}
        {signal}
        identityFile={key}
        finish={(name: string) => {
          saved = name;
          importing = false;
        }}
      />
    {:else}
      {#if saved}<div role="status">Saved in Home/{saved}</div>{/if}
      <Button
        disabled={!key || busy}
        onclick={() => {
          clear();
          saved = "";
          importing = true;
        }}
      >
        Import scan
      </Button>
      <TextField
        label="Printed phrase"
        bind:value={phrase}
        autocomplete="off"
        spellcheck={false}
        disabled={busy}
        oninput={clear}
      />
      <Button
        variant="primary"
        disabled={!key || !phrase.trim()}
        loading={busy}
        onclick={() => void run()}
      >
        Find on this device
      </Button>
      {#if error}<div role="alert">{error}</div>{/if}
      {#if result}
        <div role="status">
          {#if result.incomplete}Search incomplete. Some bills could not be
            read.{/if}
          {#if !result.matches.length}No matches in readable bills.{/if}
        </div>
        {#each result.matches as match (match.folder)}
          <div>{match.supplier} · {match.folder.slice(0, 13)}…</div>
          <Button
            disabled={busy}
            aria-label="Export original for {match.supplier}"
            onclick={() => void run(match)}
          >
            Export original
          </Button>
        {/each}
      {/if}
    {/if}
  </div>
  {#snippet actions()}
    <Button
      onclick={() => {
        open = false;
      }}
    >
      Close
    </Button>
  {/snippet}
</Dialog>

<style>
  .bills,
  label {
    display: grid;
    gap: var(--space-3);
    overflow-wrap: anywhere;
  }
  input {
    max-inline-size: 100%;
    color: var(--ink);
  }
</style>
