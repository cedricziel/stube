<script lang="ts">
  import { Button, IconButton, MenuButton, Toolbar } from "../src/index.ts";

  let { withMore = false }: { withMore?: boolean } = $props();
</script>

<Toolbar label="Formatting">
  <IconButton label="Bold" icon="check" />
  <IconButton label="Italic" icon="info" disabled />
  <IconButton label="Link" icon="share" />
  <Button>Clear</Button>
  {#if withMore}
    <input aria-label="Find" />
    <MenuButton
      label="More"
      items={[{ id: "a", label: "Archive", onselect: () => undefined }]}
    />
  {/if}
</Toolbar>
<Button>After</Button>
