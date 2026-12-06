<script lang="ts">
  import { Button, Popover, Tooltip } from "../../src/index.ts";
</script>

<Popover title="Storage">
  {#snippet trigger(props)}
    <Button {...props}>Details</Button>
  {/snippet}
  <p>3 of 10 GB used.</p>
  <Button>Manage</Button>
</Popover>

<Tooltip text="Sorts by name">
  {#snippet trigger(props)}
    <Button {...props}>Sort</Button>
  {/snippet}
</Tooltip>
