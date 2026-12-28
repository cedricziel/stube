<script lang="ts">
  import { Button, Dialog } from "../../src/index.ts";

  let {
    removable = false,
    bottom = false,
    filled = false,
    locked = false,
  }: {
    removable?: boolean;
    bottom?: boolean;
    filled?: boolean;
    locked?: boolean;
  } = $props();
  let open = $state(false);
  let shown = $state(true);
  let page = $state(false);
</script>

<Button onclick={() => (open = true)}>Rename</Button>
{#if shown}
  <Dialog
    bind:open
    title="Rename folder"
    description="Names must be unique."
    placement={bottom ? "bottom" : "center"}
    {locked}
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

<!-- Fills the screen: the content is what gives way, not the buttons. -->
<Button onclick={() => (page = true)}>Look</Button>
<Dialog
  bind:open={page}
  title="A picture with a name that takes more than one line on a phone"
  fullscreen
  fill={filled}
>
  <div data-content style:overflow="auto">
    <div style:block-size="200vh"></div>
  </div>
  {#snippet corner()}
    <Button onclick={() => (page = false)}>Close</Button>
  {/snippet}
  {#snippet actions()}
    <Button>Next</Button>
  {/snippet}
</Dialog>
