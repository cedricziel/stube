<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { saveBlob } from "./save.ts";
  import ImportBill from "./ImportBill.svelte";
  import { canExportCopy, findBills, exportBill, type Match } from "./bills.ts";

  let { ctx, onclose }: { ctx: ModuleContext; onclose: () => void } = $props();
  let open = $state(true);
  let key = $state<File>();
  let importing = $state(false);
  let creating = $state(false);
  let notice = $state("");
  const exportLabel = $derived(
    ctx.objects.save ? "Save encrypted original" : "Export original",
  );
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

  async function createKey() {
    if (busy || key || ctx.objects.save) return;
    busy = true;
    clear();
    try {
      const { generateIdentity } = await import("age-encryption");
      const secret = await generateIdentity();
      signal.throwIfAborted();
      saveBlob(new Blob([secret + "\n"]), "stube-bills.key");
      notice = "Choose the downloaded key to use it.";
    } catch {
      error = "Could not create a bill key on this device.";
    } finally {
      busy = false;
    }
  }
  function clear() {
    creating = false;
    notice = "";
    result = undefined;
    error = "";
  }
  async function run(match?: Match, decrypted = false) {
    if (!key || busy || !phrase.trim()) return;
    busy = true;
    try {
      notice = "";
      if (match && ctx.objects.save && !decrypted) {
        const { saved } = await ctx.objects.save(match.original.id);
        notice = saved ? "Encrypted original saved." : "Save cancelled.";
      } else if (match) {
        const image = await exportBill(ctx, key, match, signal);
        signal.throwIfAborted();
        if (decrypted) {
          try {
            const files = [image];
            if (!navigator.canShare({ files })) throw new Error();
            await navigator.share({ files });
          } catch (reason) {
            notice =
              reason instanceof DOMException && reason.name === "AbortError"
                ? "Export cancelled."
                : "Could not open the system share sheet. Try again.";
          }
        } else saveBlob(image, image.name);
      } else {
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
      {#if !ctx.objects.save && !key}
        {#if creating}
          Only download to a private, unsynced location. Anyone with this key
          and your files can read your bills. Back it up separately.
          <Button onclick={() => void createKey()} disabled={busy}>
            Download new private key
          </Button>
        {:else}
          <Button
            variant="quiet"
            disabled={busy}
            onclick={() => {
              creating = true;
            }}
          >
            Create a bill key
          </Button>
        {/if}
      {/if}
      {#if notice}<div role="status">{notice}</div>{/if}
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
            aria-label="{exportLabel} for {match.supplier}"
            onclick={() => void run(match)}
          >
            {exportLabel}
          </Button>
          {#if ctx.objects.save && canExportCopy(match)}
            <div>
              The decrypted photo may include your location. Choose a private
              destination in the share sheet.
            </div>
            <Button
              disabled={busy}
              aria-label="Export decrypted original for {match.supplier}"
              onclick={() => void run(match, true)}
            >
              Export decrypted original
            </Button>
          {/if}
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
