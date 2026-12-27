<script lang="ts">
  import { UploadPanel, type UploadRow } from "@stube/ui";
  import type { UploadItem, UploadQueue } from "./upload.ts";

  let { queue }: { queue: UploadQueue } = $props();

  let items = $state.raw<readonly UploadItem[]>([]);
  let paused = $state(false);
  // The queue reports every chunk; the panel redraws at most once a frame.
  $effect(() => {
    let frame = 0;
    const read = (): void => {
      frame = 0;
      items = queue.items;
      paused = queue.paused;
    };
    read();
    const stop = queue.subscribe(() => {
      frame ||= requestAnimationFrame(read);
    });
    return () => {
      stop();
      cancelAnimationFrame(frame);
    };
  });

  const rows = $derived(
    items.map(
      (item): UploadRow => ({
        id: item.id,
        name: item.name,
        fraction: item.size === 0 ? 1 : item.sent / item.size,
        state:
          item.state === "queued" || item.state === "uploading"
            ? "active"
            : item.state,
        error: item.error,
        retryable: item.retryable,
      }),
    ),
  );
</script>

<UploadPanel
  {rows}
  collapsible
  progress
  {paused}
  onpause={(pause) => {
    if (pause) queue.pause();
    else queue.resume();
  }}
  onretry={(id: string) => {
    queue.retry(id);
  }}
  oncancel={(id: string) => {
    queue.cancel(id);
  }}
  onclear={() => {
    queue.clear();
  }}
/>
