<script lang="ts">
  import Button from "./Button.svelte";
  import Menu from "./Menu.svelte";
  import type { ControlSize, MenuItem } from "./types.ts";

  let {
    label,
    items,
    variant = "secondary",
    size = "md",
  }: {
    label: string;
    items: readonly MenuItem[];
    variant?: "primary" | "secondary" | "quiet";
    size?: ControlSize;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let focus: "first" | "last" = $state("first");
</script>

<Button
  id="{id}-button"
  {variant}
  {size}
  popovertarget="{id}-menu"
  aria-haspopup="menu"
  aria-expanded={open}
  aria-controls="{id}-menu"
  style="anchor-name: --{id}"
  onkeydown={(event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    focus = event.key === "ArrowDown" ? "first" : "last";
    document.getElementById(`${id}-menu`)?.showPopover();
  }}
  onclick={() => {
    focus = "first";
  }}
>
  {label}
</Button>
<Menu
  id="{id}-menu"
  {items}
  {label}
  anchor="--{id}"
  {focus}
  ontoggle={(isOpen: boolean, restore: boolean) => {
    open = isOpen;
    if (restore) document.getElementById(`${id}-button`)?.focus();
  }}
/>
