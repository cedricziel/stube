<script lang="ts">
  import { Dialog, IconButton, Popover } from "../../src/index.ts";

  let open = $state(false);
  let there = $state(true);
</script>

<!-- Each opener, and the first control of what it opens, is an icon button with a tooltip. -->
<IconButton label="Open dialog" icon="info" onclick={() => (open = true)} />
<Popover title="Tasks">
  {#snippet trigger(props)}
    <IconButton {...props} label="Open popover" icon="bell" />
  {/snippet}
  <IconButton label="Refresh" icon="info" />
</Popover>
{#if there}
  <Dialog bind:open title="Photo">
    <IconButton
      label="Close dialog"
      icon="close"
      onclick={() => (open = false)}
    />
    <button type="button" data-remove onclick={() => (there = false)}>
      Remove
    </button>
  </Dialog>
{/if}
