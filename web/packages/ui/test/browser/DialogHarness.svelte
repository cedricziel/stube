<script lang="ts">
  import { Button, Dialog } from "../../src/index.ts";

  let {
    removable = false,
    bottom = false,
  }: { removable?: boolean; bottom?: boolean } = $props();
  let open = $state(false);
  let shown = $state(true);
</script>

<Button onclick={() => (open = true)}>Rename</Button>
{#if shown}
  <Dialog
    bind:open
    title="Rename folder"
    description="Names must be unique."
    placement={bottom ? "bottom" : "center"}
  >
    <input aria-label="Name" />
    {#snippet actions()}
      <Button onclick={() => (open = false)}>Cancel</Button>
      {#if removable}
        <Button onclick={() => (shown = false)}>Remove</Button>
      {/if}
      <Button variant="primary">Save</Button>
    {/snippet}
  </Dialog>
{/if}
