<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import { SHORTCUTS, keyLabel } from "./keys.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    open = $bindable(false),
    apple,
  }: {
    open?: boolean;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
  } = $props();
</script>

<Dialog bind:open title={t.shortcuts.title}>
  <table>
    <thead>
      <tr>
        <th scope="col">{t.shortcuts.keys}</th><th scope="col">
          {t.shortcuts.action}
        </th>
      </tr>
    </thead>
    <tbody>
      {#each SHORTCUTS as shortcut (shortcut.action)}
        <tr>
          <td>
            {#each shortcut.keys as keys, i (keys)}
              {#if i > 0}<span class="or">{t.shortcuts.or}</span>{/if}
              <kbd>{keyLabel(keys, apple)}</kbd>
            {/each}
          </td>
          <td>{t.shortcuts[shortcut.action]}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="note">
    {t.shortcuts.note(keyLabel("Mod+K", apple))}
  </p>
  {#snippet actions()}
    <Button
      variant="primary"
      onclick={() => {
        open = false;
      }}
    >
      {t.common.close}
    </Button>
  {/snippet}
</Dialog>

<style>
  table {
    inline-size: 100%;
    border-collapse: collapse;
  }

  th {
    padding: 0 var(--space-3) var(--space-2) 0;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    text-align: start;
  }

  td {
    padding: var(--space-2) var(--space-3) var(--space-2) 0;
    border-block-start: 1px solid var(--line);
    vertical-align: baseline;
  }

  td:last-child {
    overflow-wrap: anywhere;
    hyphens: auto;
  }

  kbd {
    display: inline-block;
    white-space: nowrap;
    padding: 0 var(--space-1);
    border: 1px solid var(--edge);
    border-radius: var(--radius-xs);
    background: var(--surface-sunken);
    color: var(--ink);
    font: var(--type-code);
  }

  .or {
    margin-inline: var(--space-1);
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .note {
    margin: var(--space-3) 0 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
