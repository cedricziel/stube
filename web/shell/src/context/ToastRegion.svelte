<script lang="ts">
  import { Button, IconButton } from "@stube/ui";
  import type { Toast, Toasts } from "./toasts.ts";
  import { texts } from "../texts/index.ts";

  let {
    toasts,
    timeoutMs = 6_000,
    words = texts().toasts,
  }: {
    toasts: Toasts;
    timeoutMs?: number;
    /** Set where the desktop's texts are not loaded, as on a link's page. */
    words?: ReturnType<typeof texts>["toasts"];
  } = $props();

  let list: readonly Toast[] = $state([]);

  // Toasts with an action stay until used or dismissed; the rest leave after `timeoutMs`.
  $effect(() => {
    const timers: Record<number, ReturnType<typeof setTimeout>> = {};
    const sync = (): void => {
      // Read the plain list: reading the `$state` proxy back here would rerun the effect.
      const current = toasts.list;
      list = current;
      for (const toast of current)
        if (!toast.action && !(toast.id in timers))
          timers[toast.id] = setTimeout(() => {
            toasts.dismiss(toast.id);
          }, timeoutMs);
    };
    sync();
    const stop = toasts.subscribe(sync);
    return () => {
      stop();
      for (const timer of Object.values(timers)) clearTimeout(timer);
    };
  });
</script>

<!-- Present from the start, so screen readers announce what is added later. -->
<section class="toasts" aria-label={words.label} aria-live="polite">
  {#each list as toast (toast.id)}
    <div class="toast" data-kind={toast.kind} role="status">
      <span class="message">{toast.message}</span>
      {#if toast.action}
        {const action = $derived(toast.action)}
        <Button
          variant="quiet"
          onclick={() => {
            action.run();
            toasts.dismiss(toast.id);
          }}
        >
          {action.label}
        </Button>
      {/if}
      <IconButton
        icon="close"
        label={words.dismiss}
        onclick={() => {
          toasts.dismiss(toast.id);
        }}
      />
    </div>
  {/each}
</section>

<style>
  .toasts {
    position: fixed;
    inset-block-end: var(--space-16);
    inset-inline: 0;
    z-index: var(--layer-toast);
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    pointer-events: none;
  }

  .toast {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    gap: var(--space-3);
    max-inline-size: min(36rem, calc(100vw - 2 * var(--space-4)));
    padding-block: var(--space-2);
    padding-inline: var(--space-4) var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
    color: var(--ink);
    font: var(--type-body);
    pointer-events: auto;
  }

  .toast[data-kind="error"] {
    border-color: var(--danger);
  }

  .toast[data-kind="success"] {
    border-color: var(--success);
  }

  /* On a narrow screen the buttons take a line of their own. */
  .message {
    flex: 1 1 14rem;
  }
</style>
