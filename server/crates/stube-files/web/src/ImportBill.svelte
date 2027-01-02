<script lang="ts">
  import { onDestroy } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { INSUFFICIENT_STORAGE } from "@stube/upload";
  import { Button, TextField } from "@stube/ui";
  import { fileBill } from "./file-bill.ts";
  import { billsTexts } from "./texts/bills.ts";
  let {
    ctx,
    signal,
    identityFile,
    finish,
  }: {
    ctx: ModuleContext;
    signal: AbortSignal;
    identityFile: File;
    finish: (name: string) => void;
  } = $props();
  const t = billsTexts().scan;
  let photo = $state<File>();
  let text = $state("");
  let supplier = $state("");
  let reviewing = $state(false);
  let busy = $state(false);
  let error = $state("");
  let folder = $state("");
  let reading = $state(false);
  let worker: Worker | undefined;
  let timer: number | undefined;
  function stop() {
    worker?.terminate();
    worker = undefined;
    window.clearTimeout(timer);
    reading = false;
  }
  onDestroy(stop);
  function failed() {
    stop();
    error = t.nothing;
  }
  function recognize() {
    if (!photo || reading || busy) return;
    error = "";
    reviewing = false;
    if (photo.size > 20 * 1024 * 1024) {
      error = t.tooLarge;
      return;
    }
    reading = true;
    try {
      worker = new Worker(new URL("./recognize.worker.ts", import.meta.url), {
        type: "module",
      });
      worker.onmessage = (event: MessageEvent<string>) => {
        if (!event.data) {
          failed();
          return;
        }
        text = event.data;
        stop();
      };
      worker.onerror = failed;
      worker.onmessageerror = failed;
      timer = window.setTimeout(failed, 60000);
      worker.postMessage(photo);
    } catch {
      failed();
    }
  }
  async function save() {
    if (!photo || busy || !reviewing) return;
    busy = true;
    error = "";
    folder = "";
    try {
      const saved = await fileBill(
        ctx,
        signal,
        identityFile,
        photo,
        supplier,
        text,
        (name) => {
          folder = name;
        },
      );
      if (!signal.aborted) finish(saved);
    } catch (refused) {
      if (
        refused instanceof ProblemError &&
        refused.type === INSUFFICIENT_STORAGE
      )
        error = folder
          ? `${t.full(refused)} ${t.part(folder)}`
          : t.full(refused);
      else error = folder ? t.part(folder) : t.failed;
    } finally {
      busy = false;
    }
  }
</script>

<label>
  {t.photo}
  <input
    type="file"
    accept="image/jpeg,image/png"
    disabled={busy || reading}
    onchange={(event) => {
      photo = event.currentTarget.files?.[0];
      reviewing = false;
      text = "";
      error = "";
    }}
  />
</label>
{t.about}
{#if reading}
  <Button onclick={stop}>{t.stop}</Button>
{:else if !text}
  <Button disabled={!photo || busy} onclick={recognize}>
    {t.recognize}
  </Button>
{/if}
<TextField
  label={t.text}
  rows={5}
  autocomplete="off"
  spellcheck={false}
  bind:value={text}
  disabled={busy || reading}
  oninput={() => {
    reviewing = false;
    error = "";
  }}
/>
{#if reviewing}
  <TextField
    label={t.supplier}
    bind:value={supplier}
    autocomplete="off"
    spellcheck={false}
    disabled={busy}
  />
  {t.encrypted}
  <Button
    variant="primary"
    loading={busy}
    disabled={!supplier.trim()}
    onclick={() => void save()}
  >
    {t.save}
  </Button>
{:else}
  <Button
    disabled={!photo || !text.trim()}
    onclick={() => {
      supplier = text.trim().split(/\r?\n/u)[0] ?? "";
      reviewing = true;
    }}
  >
    {t.review}
  </Button>
{/if}
{#if error}<div role="alert">{error}</div>{/if}
<Button
  variant="quiet"
  disabled={busy}
  onclick={() => {
    finish("");
  }}
>
  {t.back}
</Button>

<style>
  label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
  }
  input {
    max-inline-size: 100%;
    min-inline-size: 0;
    color: var(--ink);
  }
</style>
