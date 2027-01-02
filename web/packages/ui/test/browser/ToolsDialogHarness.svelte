<script lang="ts">
  import { Button, Dialog, IconButton } from "../../src/index.ts";

  let { title }: { title: string } = $props();
</script>

<Dialog open {title} fullscreen fill>
  <Button>Content</Button>
  {#snippet tools()}
    <IconButton label="Info" icon="info" />
    <IconButton label="Download" icon="download" />
  {/snippet}
  {#snippet corner()}
    <IconButton label="Close" icon="close" />
  {/snippet}
</Dialog>
