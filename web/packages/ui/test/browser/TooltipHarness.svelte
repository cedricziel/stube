<script lang="ts">
  import { Button, Dialog, IconButton } from "../../src/index.ts";

  let open = $state(false);
</script>

<!-- As the photo viewer: the first control below the title is an icon button. -->
<Button onclick={() => (open = true)}>Open photo</Button>
<Dialog bind:open title="Photo">
  {#snippet corner()}
    <IconButton label="Close" icon="close" onclick={() => (open = false)} />
  {/snippet}
  {#snippet actions()}
    <IconButton label="Info" icon="info" />
    <IconButton label="Next photo" icon="chevron-right" />
  {/snippet}
</Dialog>
