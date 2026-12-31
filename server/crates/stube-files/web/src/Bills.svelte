<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { saveBlob } from "./save.ts";
  import ImportBill from "./ImportBill.svelte";
  import { billsTexts } from "./texts/bills.ts";
  import { canExportCopy, findBills, exportBill, type Match } from "./bills.ts";

  let { ctx, onclose }: { ctx: ModuleContext; onclose: () => void } = $props();
  const t = billsTexts();
  let open = $state(true);
  let key = $state<File>();
  let importing = $state(false);
  let creating = $state(false);
  let notice = $state("");
  const exportLabel = $derived(ctx.objects.save ? t.save : t.download);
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
      notice = t.keyMade;
    } catch {
      error = t.keyFailed;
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
        notice = saved ? t.saved : t.notSaved;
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
                ? t.notShared
                : t.shareFailed;
          }
        } else saveBlob(image, image.name);
      } else {
        clear();
        result = await findBills(ctx, key, phrase, signal);
      }
    } catch {
      result = undefined;
      error = t.unread;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open title={t.title} {onclose}>
  <div class="bills">
    {t.about}
    <label>
      {t.key}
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
          {t.keyAbout}
          <Button onclick={() => void createKey()} disabled={busy}>
            {t.downloadKey}
          </Button>
        {:else}
          <Button
            variant="quiet"
            disabled={busy}
            onclick={() => {
              creating = true;
            }}
          >
            {t.makeKey}
          </Button>
        {/if}
      {/if}
      {#if notice}<div role="status">{notice}</div>{/if}
      {#if saved}<div role="status">{t.savedIn(saved)}</div>{/if}
      <Button
        disabled={!key || busy}
        onclick={() => {
          clear();
          saved = "";
          importing = true;
        }}
      >
        {t.importScan}
      </Button>
      <TextField
        label={t.phrase}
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
        {t.find}
      </Button>
      {#if error}<div role="alert">{error}</div>{/if}
      {#if result}
        <div role="status">
          {#if result.incomplete}{t.incomplete}{/if}
          {#if !result.matches.length}{t.none}{/if}
        </div>
        {#each result.matches as match (match.folder)}
          <div>{match.supplier} · {match.folder.slice(0, 13)}…</div>
          <Button
            disabled={busy}
            aria-label={t.of(exportLabel, match.supplier)}
            onclick={() => void run(match)}
          >
            {exportLabel}
          </Button>
          {#if ctx.objects.save && canExportCopy(match)}
            <div>
              {t.shareAbout}
            </div>
            <Button
              disabled={busy}
              aria-label={t.of(t.share, match.supplier)}
              onclick={() => void run(match, true)}
            >
              {t.share}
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
      {t.close}
    </Button>
  {/snippet}
</Dialog>

<style>
  .bills,
  label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    overflow-wrap: anywhere;
  }
  input {
    max-inline-size: 100%;
    color: var(--ink);
  }
</style>
