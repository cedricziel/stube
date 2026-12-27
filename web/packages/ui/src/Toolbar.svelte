<script lang="ts">
  import type { Snippet } from "svelte";
  import { navTarget } from "./focus.ts";

  let {
    label,
    orientation = "horizontal",
    children,
  }: {
    label: string;
    orientation?: "horizontal" | "vertical";
    children: Snippet;
  } = $props();

  // Not tabindex-based: the toolbar itself sets every item's tabindex.
  const ITEMS =
    "button, input, select, textarea, a[href], [role=combobox], [role=checkbox], [role=radio]";
  /** Keys a text field needs for its caret. */
  const TEXT_ENTRY =
    "input:not([type=checkbox], [type=radio], [type=button]), textarea";
  let toolbar: HTMLElement | undefined = $state();
  let current: HTMLElement | null = null;

  const items = (): HTMLElement[] =>
    toolbar
      ? [...toolbar.querySelectorAll<HTMLElement>(ITEMS)].filter(
          (item) =>
            !item.matches(":disabled") &&
            !item.closest("[hidden]") &&
            // Controls inside a menu or popover belong to that overlay.
            item.parentElement?.closest("[popover], [role=toolbar]") ===
              toolbar,
        )
      : [];

  /** One tab stop: the item used last, or the first. */
  function sync(): void {
    const list = items();
    if (!current || !list.includes(current)) current = list[0] ?? null;
    for (const item of list) item.tabIndex = item === current ? 0 : -1;
  }

  $effect(() => {
    if (!toolbar) return;
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(toolbar, {
      subtree: true,
      childList: true,
      attributeFilter: ["disabled", "hidden"],
    });
    return () => {
      observer.disconnect();
    };
  });
</script>

<div
  bind:this={toolbar}
  class="toolbar {orientation}"
  role="toolbar"
  tabindex="-1"
  aria-label={label}
  aria-orientation={orientation}
  onfocusin={(event) => {
    if (event.target instanceof HTMLElement && items().includes(event.target)) {
      current = event.target;
      sync();
    }
  }}
  onkeydown={(event) => {
    const list = items();
    const target = event.target as HTMLElement;
    if (
      event.defaultPrevented ||
      !list.includes(target) ||
      target.matches(TEXT_ENTRY)
    )
      return;
    const to = navTarget(
      event.key,
      current ? list.indexOf(current) : 0,
      list.length,
      { orientation, wrap: false },
    );
    const next = to === undefined ? undefined : list[to];
    if (!next) return;
    event.preventDefault();
    current = next;
    sync();
    next.focus();
  }}
>
  {@render children()}
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .vertical {
    flex-direction: column;
  }
</style>
