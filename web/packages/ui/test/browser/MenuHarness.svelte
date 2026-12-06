<script lang="ts">
  import { MenuButton, type IconName } from "../../src/index.ts";

  let { onselect, icon }: { onselect: (id: string) => void; icon?: IconName } =
    $props();
  let field: HTMLInputElement | undefined = $state();
</script>

<MenuButton
  label="Actions"
  {icon}
  items={[
    {
      id: "rename",
      label: "Rename",
      onselect: () => {
        onselect("rename");
      },
    },
    {
      id: "move",
      label: "Move",
      disabled: true,
      onselect: () => {
        onselect("move");
      },
    },
    {
      id: "share",
      label: "Share",
      onselect: () => {
        onselect("share");
        field?.focus();
      },
    },
    { id: "save", label: "Save", onselect: () => undefined },
    {
      id: "delete",
      label: "Delete",
      danger: true,
      onselect: () => {
        onselect("delete");
      },
    },
  ]}
/>
<input bind:this={field} aria-label="Share with" />
