<script lang="ts">
  import { Tabs } from "../src/index.ts";

  let {
    onchange,
    spaced = false,
  }: { onchange?: (id: string) => void; spaced?: boolean } = $props();
</script>

<Tabs
  label="Settings"
  tabs={[
    {
      id: spaced ? "file sharing" : "general",
      label: spaced ? "File sharing" : "General",
    },
    { id: "storage", label: "Storage" },
    { id: "apps", label: "Apps" },
  ]}
  {onchange}
>
  {#snippet panel(id)}
    <p>Panel {id}</p>
  {/snippet}
</Tabs>
