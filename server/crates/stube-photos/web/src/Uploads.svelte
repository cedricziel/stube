<script lang="ts">
  import { Button, UploadPanel, type UploadRow } from "@stube/ui";
  import { uploadTexts } from "./texts/upload-en.ts";
  import { sayUpload } from "./upload-notes.ts";
  import type { UploadItem } from "./upload-queue.ts";
  import { uploads } from "./uploads.ts";

  let items = $state.raw<readonly UploadItem[]>([]);
  // The queue reports every chunk; the panel redraws at most once a frame.
  $effect(() => {
    let frame = 0;
    const read = (): void => {
      frame = 0;
      items = uploads.items;
    };
    read();
    const stop = uploads.subscribe(() => {
      frame ||= requestAnimationFrame(read);
    });
    return () => {
      stop();
      cancelAnimationFrame(frame);
    };
  });

  const words = uploadTexts();
  const WAITING: Partial<Record<UploadItem["state"], string>> = {
    held: words.held,
    adding: words.adding,
  };
  const say = (note: string | null): string | null => note && sayUpload(note, words);
  const rows = $derived(
    items.map(
      (item): UploadRow => ({
        id: item.id,
        name: item.name,
        fraction: item.size === 0 ? 1 : item.sent / item.size,
        state:
          item.state === "done" ||
          item.state === "failed" ||
          item.state === "cancelled"
            ? item.state
            : "active",
        error: say(item.note),
        note: WAITING[item.state] ?? say(item.note),
        retryable: item.retryable,
        preparing: item.state === "uploading" ? item.preparing : null,
      }),
    ),
  );
  const held = $derived(items.some((item) => item.state === "held"));
</script>

{#if held}
  <div class="held" role="alert">
    <p>{words.sharedHome}</p>
    <Button
      variant="primary"
      onclick={() => {
        uploads.uploadAnyway();
      }}>{words.anyway}</Button
    >
    <Button
      onclick={() => {
        uploads.cancelHeld();
      }}>{words.cancel}</Button
    >
  </div>
{/if}
<UploadPanel
  collapsible
  {rows}
  onretry={(id: string) => {
    uploads.retry(id);
  }}
  oncancel={(id: string) => {
    uploads.cancel(id);
  }}
  onclear={() => {
    uploads.clear();
  }}
/>

<style>
  .held {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-6);
    border-block-start: 1px solid var(--line);
    background: var(--warning-soft);
  }

  .held p {
    flex: 1 1 16rem;
    margin: 0;
  }
</style>
