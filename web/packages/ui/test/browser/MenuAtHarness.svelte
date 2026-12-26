<script lang="ts">
  import { Menu } from "../../src/index.ts";

  let { onselect }: { onselect: (id: string) => void } = $props();
  let at: { x: number; y: number } | null = $state(null);
</script>

<button
  type="button"
  oncontextmenu={(event) => {
    event.preventDefault();
    event.currentTarget.focus();
    at = { x: event.clientX, y: event.clientY };
  }}
>
  Photo
</button>
<p>Elsewhere</p>
<Menu
  id="at-menu"
  label="Photo actions"
  {at}
  items={[
    {
      id: "open",
      label: "Open",
      hint: "Enter",
      onselect: () => {
        onselect("open");
      },
    },
    {
      id: "remove",
      label: "Remove",
      danger: true,
      onselect: () => {
        onselect("remove");
      },
    },
  ]}
  ontoggle={(open) => {
    if (!open) at = null;
  }}
/>
