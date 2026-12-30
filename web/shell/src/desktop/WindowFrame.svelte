<script lang="ts">
  import {
    IconButton,
    MenuButton,
    type IconName,
    type MenuItem,
  } from "@stube/ui";
  import type { Snippet } from "svelte";
  import { on } from "svelte/events";
  import type { AdjustMode, WindowEntry, Windows } from "../context/windows.ts";
  import * as wm from "../wm/index.ts";
  import { lowQuery } from "./low.ts";
  import { pointerDrag } from "./pointer.ts";
  import { watchInput } from "./held-input.ts";
  import { movingFocus, remember } from "../keys/regions.ts";
  import AppTile from "../apps/AppTile.svelte";
  import { iconOf } from "../dock/dock.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    windows,
    state,
    entry,
    focused,
    layer,
    area,
    onpreview,
    compact = false,
    children,
  }: {
    windows: Windows;
    state: wm.WindowState;
    entry: WindowEntry;
    focused: boolean;
    /** Stacking position above `--layer-window`; higher is on top. */
    layer: number;
    /** The desktop area's box in the viewport, to turn pointer positions into area positions. */
    area: () => DOMRect;
    /** The snap preview while a move hovers a snap zone, else null. */
    onpreview: (rect: wm.Rect | null) => void;
    /** Full screen, and hidden unless on top (design D15). */
    compact?: boolean;
    children: Snippet;
  } = $props();

  const EDGES: readonly wm.ResizeEdge[] = [
    "n",
    "s",
    "e",
    "w",
    "ne",
    "nw",
    "se",
    "sw",
  ];

  const uid = $props.id();
  /** The keyboard leaves room for a few lines, so the content gets all of it. */
  const low = lowQuery();
  const maximised = $derived(state.snapped?.zone === "maximised");
  /** Minimised, or behind the one app compact mode shows. */
  const away = $derived(state.minimised || (compact && !focused));
  const adjusting = $derived(
    windows.adjusting?.id === state.id ? windows.adjusting.mode : null,
  );

  const at = (event: PointerEvent): wm.Point => {
    const box = area();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  };

  /** Presses on the title bar's controls and its open menu are not drags. */
  const onControl = (event: Event): boolean =>
    (event.target as Element).closest("button, [role=menu]") !== null;

  let grab: wm.Grab = { x: 0, y: 0 };
  const moveDrag = pointerDrag({
    start: (event) => {
      if (compact || onControl(event)) return false;
      grab = wm.grabAt(windows.desktop, state.id, at(event));
      return true;
    },
    move: (event) => {
      const point = at(event);
      windows.update((d) => wm.move(d, state.id, point, grab));
      onpreview(wm.snapPreview(windows.desktop.area, point) ?? null);
    },
    end: (event, released) => {
      onpreview(null);
      if (released) windows.update((d) => wm.release(d, state.id, at(event)));
      windows.keepPlace(state.id);
    },
  });

  const resizeDrag = (edge: wm.ResizeEdge) => {
    // Where the edge is relative to the press, so the edge does not jump to the pointer.
    let offset: wm.Point = { x: 0, y: 0 };
    return pointerDrag({
      start: (event) => {
        const { x, y, width, height } = state.rect;
        const p = at(event);
        offset = {
          x: edge.includes("e")
            ? x + width - p.x
            : edge.includes("w")
              ? x - p.x
              : 0,
          y: edge.includes("s")
            ? y + height - p.y
            : edge.includes("n")
              ? y - p.y
              : 0,
        };
        return true;
      },
      move: (event) => {
        const p = at(event);
        const point = { x: p.x + offset.x, y: p.y + offset.y };
        windows.update((d) => wm.resize(d, state.id, edge, point));
      },
      end: () => {
        windows.keepPlace(state.id);
      },
    });
  };

  const close = (): void => {
    void windows.close(state.id);
  };
  const snapTo = (zone: wm.SnapZone) => () => {
    windows.update((d) => wm.snap(d, state.id, zone));
  };

  type Action = MenuItem & { readonly icon: IconName };
  const controls: readonly Action[] = $derived([
    {
      id: "minimise",
      label: t.window.minimise,
      icon: "minimize",
      onselect: () => {
        windows.minimise(state.id);
      },
    },
    {
      id: "maximise",
      label: maximised ? t.window.restore : t.window.maximise,
      icon: maximised ? "restore" : "maximize",
      onselect: () => {
        windows.toggleMaximise(state.id);
      },
    },
    {
      id: "close",
      label: t.common.close,
      icon: "close",
      danger: true,
      onselect: close,
    },
  ]);
  const hint = $derived(
    adjusting === "resize" ? t.window.resizeHint : t.window.moveHint,
  );
  const adjust = (mode: AdjustMode) => () => {
    windows.startAdjust(state.id, mode);
  };
  const menuItems: readonly MenuItem[] = $derived([
    { id: "move", label: t.window.move, onselect: adjust("move") },
    { id: "resize", label: t.window.resize, onselect: adjust("resize") },
    ...controls.slice(0, 2),
    { id: "snap-left", label: t.window.snapLeft, onselect: snapTo("left") },
    { id: "snap-right", label: t.window.snapRight, onselect: snapTo("right") },
    ...controls.slice(2),
  ]);
</script>

<section
  class="window"
  class:focused
  class:maximised
  class:adjusting
  data-window={state.id}
  tabindex="-1"
  aria-labelledby="{uid}-title"
  class:compact
  class:low={low.current}
  hidden={away}
  inert={away}
  style:left="{state.rect.x}px"
  style:top="{state.rect.y}px"
  style:width="{state.rect.width}px"
  style:height="{state.rect.height}px"
  style:z-index="calc(var(--layer-window) + {layer})"
  {@attach (el: HTMLElement) => {
    // A press or keyboard focus inside a background window raises it (design D7); in a
    // turned-off window it closes the window (design D10).
    const raise = (): void => {
      if (entry.turnedOff) void windows.close(state.id);
      else if (!focused) windows.focus(state.id);
    };
    const input = watchInput(el);
    const offs = [
      input.stop,
      windows.holder(state.id, input.holds),
      on(el, "pointerdown", raise, { capture: true }),
      on(el, "focusin", (event) => {
        remember(el, event);
        // Focus the shell moves here is not the person using a turned-off window.
        if (!(entry.turnedOff && movingFocus())) raise();
      }),
    ];
    return () => {
      for (const off of offs) off();
    };
  }}
>
  <header
    class="title-bar"
    {@attach moveDrag}
    {@attach (el: HTMLElement) =>
      on(el, "dblclick", (event) => {
        if (!compact && !onControl(event)) windows.toggleMaximise(state.id);
      })}
  >
    {#snippet tile()}
      <AppTile app={entry.module.id} icon={iconOf(entry.module)} small />
    {/snippet}
    {#if compact}
      {@render tile()}
    {:else}
      <MenuButton
        label={t.window.menu}
        icon="menu"
        face={tile}
        size="sm"
        items={menuItems}
      />
    {/if}
    <h2 id="{uid}-title" class="title">{entry.title}</h2>
    <div class="controls">
      <!-- In compact mode only Close is left, at touch size. -->
      {#each compact ? controls.filter((c) => c.id === "close") : controls as control (control.id)}
        <IconButton
          label={control.label}
          icon={control.icon}
          size={compact ? "lg" : "sm"}
          onclick={control.onselect}
        />
      {/each}
    </div>
  </header>
  <div class="body">{@render children()}</div>
  {#if adjusting}
    <p class="adjust-hint" aria-hidden="true">{hint}</p>
  {/if}
  <!-- Always present, so screen readers announce the text when it appears. -->
  <span class="visually-hidden" role="status">{adjusting ? hint : ""}</span>
  {#if !maximised && !compact}
    {#each EDGES as edge (edge)}
      <div
        class="edge {edge}"
        data-edge={edge}
        aria-hidden="true"
        {@attach resizeDrag(edge)}
      ></div>
    {/each}
  {/if}
</section>

<style>
  .window {
    position: absolute;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-window-inactive);
  }

  .window:focus {
    outline: none;
  }

  .window.focused {
    box-shadow: var(--shadow-window);
  }

  /* After the focused rule: a frame with keyboard focus is always the focused window. */
  .window:focus-visible {
    box-shadow: var(--shadow-window), var(--focus-ring);
  }

  .window.adjusting {
    box-shadow: var(--shadow-window), var(--focus-ring);
  }

  .adjust-hint {
    position: absolute;
    inset-block-start: calc(var(--titlebar) + var(--space-3));
    inset-inline: var(--space-3);
    z-index: 2;
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
    color: var(--ink);
    font: var(--type-body);
    text-align: center;
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .window.maximised {
    border-color: transparent;
    border-radius: 0;
  }

  /* Over the inline geometry, which stays as it is for the return to desktop width. */
  .window:is(.compact, .low) {
    inset: 0 !important;
    width: auto !important;
    height: auto !important;
    border: 0;
    border-radius: 0;
    box-shadow: none;
  }

  .window.low > .title-bar {
    display: none;
  }

  .window[hidden] {
    display: none;
  }

  .title-bar {
    position: relative;
    /* Above the corner grips, so they never cover the controls. */
    z-index: 1;
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2);
    height: var(--titlebar);
    padding-inline: var(--space-2);
    border-bottom: 1px solid var(--line);
    border-start-start-radius: inherit;
    border-start-end-radius: inherit;
    background: var(--surface-sunken);
    cursor: default;
    touch-action: none;
    user-select: none;
  }

  .focused .title-bar {
    background: var(--surface-raised);
  }

  .title {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .focused .title {
    color: var(--ink);
  }

  .controls {
    display: flex;
    gap: var(--space-1);
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    border-end-start-radius: inherit;
    border-end-end-radius: inherit;
  }

  .edge {
    position: absolute;
    touch-action: none;
  }

  .n,
  .s {
    inset-inline: var(--resize-edge);
    height: var(--resize-edge);
    cursor: ns-resize;
  }

  .e,
  .w {
    inset-block: var(--resize-edge);
    width: var(--resize-edge);
    cursor: ew-resize;
  }

  .ne,
  .nw,
  .se,
  .sw {
    width: calc(2 * var(--resize-edge));
    height: calc(2 * var(--resize-edge));
  }

  .n,
  .ne,
  .nw {
    top: calc(-1 * var(--resize-edge) / 2);
  }

  .s,
  .se,
  .sw {
    bottom: calc(-1 * var(--resize-edge) / 2);
  }

  .e,
  .ne,
  .se {
    right: calc(-1 * var(--resize-edge) / 2);
  }

  .w,
  .nw,
  .sw {
    left: calc(-1 * var(--resize-edge) / 2);
  }

  .ne,
  .sw {
    cursor: nesw-resize;
  }

  .nw,
  .se {
    cursor: nwse-resize;
  }

  /* The corner grip shows on hover. */
  .se::after {
    position: absolute;
    right: calc(var(--resize-edge) / 2 + 2px);
    bottom: calc(var(--resize-edge) / 2 + 2px);
    width: var(--resize-edge);
    height: var(--resize-edge);
    border-right: 2px solid var(--line-strong);
    border-bottom: 2px solid var(--line-strong);
    border-end-end-radius: var(--radius-xs);
    content: "";
    opacity: 0;
    transition: opacity var(--duration-fast) var(--easing-standard);
  }

  .window:hover .se::after {
    opacity: 1;
  }

  :global([data-motion="reduce"]) .se::after {
    transition: none;
  }
</style>
