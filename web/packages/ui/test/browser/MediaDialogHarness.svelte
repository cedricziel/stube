<script lang="ts">
  import { Button, Dialog } from "../../src/index.ts";

  let { tone }: { tone?: "surface" | "media" } = $props();
</script>

<Dialog
  open
  fullscreen
  title="Harbour"
  description="Photo 1 of 3"
  {...tone ? { tone } : {}}
>
  <p data-panel style:background="var(--surface-raised)">Taken in July</p>
  {#snippet actions()}
    <Button variant="quiet">Next</Button>
  {/snippet}
</Dialog>
