<script lang="ts">
  import type { Snippet } from "svelte";
  import { createAttachmentKey } from "svelte/attachments";
  import Button from "./Button.svelte";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import Menu from "./Menu.svelte";
  import type { ControlSize, IconName, MenuItem } from "./types.ts";

  let {
    label,
    items,
    variant = "secondary",
    size = "md",
    icon,
    face,
    caret = false,
    caption,
    current = false,
  }: {
    label: string;
    items: readonly MenuItem[];
    variant?: "primary" | "secondary" | "quiet";
    size?: ControlSize;
    /** Shows only this icon, with `label` as the accessible name. */
    icon?: IconName | undefined;
    /** Drawn in place of the icon of an icon-only button. */
    face?: Snippet | undefined;
    /** Marks a button that carries a name, not a command, as one that opens a menu. */
    caret?: boolean;
    /** A short name under the icon; `label` must contain it. */
    caption?: string | undefined;
    /** Marks an icon-only button as standing for what is in front. */
    current?: boolean;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let focus: "first" | "last" = $state("first");
  /** Kept, because an app is in a shadow root, where `document` finds nothing by its ID. */
  let button: HTMLElement | undefined;
  const menu = (): HTMLElement | null | undefined =>
    (
      button?.getRootNode() as Document | ShadowRoot | undefined
    )?.getElementById(`${id}-menu`);
</script>

{#snippet trigger()}
  {const attributes = $derived({
    id: `${id}-button`,
    [createAttachmentKey()]: (node: HTMLElement) => {
      button = node;
    },
    size,
    popovertarget: `${id}-menu`,
    "aria-haspopup": "menu" as const,
    "aria-expanded": open,
    "aria-controls": `${id}-menu`,
    style: `anchor-name: --${id}`,
    onkeydown: (event: KeyboardEvent) => {
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      event.preventDefault();
      focus = event.key === "ArrowDown" ? "first" : "last";
      menu()?.showPopover();
    },
    onclick: () => {
      focus = "first";
    },
  })}
  {#if icon}
    <IconButton
      {...attributes}
      {label}
      {icon}
      {face}
      {caption}
      aria-current={current ? "true" : undefined}
    />
  {:else}
    <Button {...attributes} {variant}>
      {label}{#if caret}<Icon name="chevron-down" size="sm" />{/if}
    </Button>
  {/if}
{/snippet}
{@render trigger()}
<Menu
  id="{id}-menu"
  {items}
  {label}
  anchor="--{id}"
  {focus}
  invoker={() => button}
  ontoggle={(isOpen: boolean, restore: boolean) => {
    open = isOpen;
    if (restore) button?.focus();
  }}
/>
