<script lang="ts">
  import { MenuButton } from "../../src/index.ts";

  let { onselect }: { onselect?: (id: string) => void } = $props();
  let chosen = $state("photos");
  const radio = (id: string, label: string) => ({
    id,
    label,
    checked: chosen === id,
    onselect: () => {
      chosen = id;
      onselect?.(id);
    },
  });
</script>

<MenuButton
  label="Show"
  items={[
    radio("all", "All"),
    radio("photos", "Photos"),
    radio("videos", "Videos"),
    { id: "refresh", label: "Refresh", onselect: () => undefined },
  ]}
/>
