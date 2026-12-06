<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import { SHORTCUTS, keyLabel } from "./keys.ts";

  let {
    open = $bindable(false),
    apple,
  }: {
    open?: boolean;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
  } = $props();
</script>

<Dialog bind:open title="Keyboard shortcuts">
  <table>
    <thead>
      <tr><th scope="col">Keys</th><th scope="col">Action</th></tr>
    </thead>
    <tbody>
      {#each SHORTCUTS as shortcut (shortcut.action)}
        <tr>
          <td>
            {#each shortcut.keys as keys, i (keys)}
              {#if i > 0}<span class="or">or</span>{/if}
              <kbd>{keyLabel(keys, apple)}</kbd>
            {/each}
          </td>
          <td>{shortcut.action}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="note">
    Shortcuts other than {keyLabel("Mod+K", apple)}, F6 and Escape do nothing
    while you type in a text field.
  </p>
  {#snippet actions()}
    <Button
      variant="primary"
      onclick={() => {
        open = false;
      }}
    >
      Close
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

  td:first-child {
    white-space: nowrap;
  }

  kbd {
    display: inline-block;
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
