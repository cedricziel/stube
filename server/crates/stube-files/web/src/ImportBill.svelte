<script lang="ts">
  import { onDestroy } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { fileBill } from "./file-bill.ts";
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
    error =
      "No text recognized. Try a clearer image or enter the words yourself.";
  }
  function recognize() {
    if (!photo || reading || busy) return;
    error = "";
    reviewing = false;
    if (photo.size > 20 * 1024 * 1024) {
      error = "Choose a photo up to 20 MiB.";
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
    } catch {
      error = folder
        ? `Check Home/${folder} for an incomplete upload. Saving again creates a new folder.`
        : "Check the image, key and access to a private Home.";
    } finally {
      busy = false;
    }
  }
</script>

<label>
  Bill photo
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
Use a JPEG or PNG up to 20 MiB. Read English text locally or enter it below.
{#if reading}
  <Button onclick={stop}>Cancel recognition</Button>
{:else if !text}
  <Button disabled={!photo || busy} onclick={recognize}>
    Recognize on this device
  </Button>
{/if}
<label>
  Recognized text
  <textarea
    rows="5"
    autocomplete="off"
    spellcheck={false}
    bind:value={text}
    disabled={busy || reading}
    oninput={() => {
      reviewing = false;
      error = "";
    }}></textarea>
</label>
{#if reviewing}
  <TextField
    label="Supplier"
    bind:value={supplier}
    autocomplete="off"
    spellcheck={false}
    disabled={busy}
  />
  Only the encrypted photo and text go to Home. Keep a backup of your key.
  <Button
    variant="primary"
    loading={busy}
    disabled={!supplier.trim()}
    onclick={() => void save()}
  >
    Confirm and save encrypted bill
  </Button>
{:else}
  <Button
    disabled={!photo || !text.trim()}
    onclick={() => {
      supplier = text.trim().split(/\r?\n/u)[0] ?? "";
      reviewing = true;
    }}
  >
    Review on this device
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
  Back
</Button>

<style>
  label {
    display: grid;
    gap: var(--space-2);
  }
  input,
  textarea {
    max-inline-size: 100%;
    min-inline-size: 0;
    color: var(--ink);
  }
  textarea {
    background: var(--surface-sunken);
    font: inherit;
    padding: var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    resize: vertical;
  }
</style>
