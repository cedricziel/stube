/**
 * The shell's keyboard shortcuts (design D14). One capture listener on the window sees every key
 * before module code, also from inside a module's shadow root, and ignores shortcuts while a text
 * field has focus, except `Mod+K` and `Escape`.
 */
import { type Texts, texts } from "../texts/index.ts";
import type { ManifestModule } from "../boot/types.ts";
import type { Windows } from "../context/windows.ts";
import * as wm from "../wm/index.ts";

export interface ShellKeysOptions {
  readonly windows: Windows;
  /** Whether `Mod` is ⌘ rather than Ctrl. */
  readonly apple: boolean;
  /** The dock's apps in order, for `Alt+1` … `Alt+9`. */
  dockApps(): readonly ManifestModule[];
  launcher(): void;
  overview(): void;
  /** Opens the window menu of window `id`. */
  windowMenu(id: string): void;
  /** Moves focus to the next (`1`) or previous (`-1`) region. */
  region(step: 1 | -1): void;
}

type Action =
  | { readonly kind: "launcher" | "overview" | "close" | "menu" }
  | { readonly kind: "cycle" | "region"; readonly step: 1 | -1 }
  | { readonly kind: "app"; readonly index: number }
  | { readonly kind: "snap"; readonly zone: "left" | "right" }
  | { readonly kind: "up" | "down" };

export interface Shortcut {
  /** Key names joined by `+`, with `Mod` for ⌘ or Ctrl. */
  readonly keys: readonly string[];
  /** What it does, by its name in the catalogue. */
  readonly action: keyof Texts["shortcuts"];
}

/** Every shell shortcut, as the overview lists them. */
export const SHORTCUTS: readonly Shortcut[] = [
  { keys: ["Mod+K"], action: "launcher" },
  {
    keys: ["F6", "Shift+F6"],
    action: "region",
  },
  { keys: ["Alt+`", "Alt+Shift+`"], action: "cycle" },
  { keys: ["Alt+1 … Alt+9"], action: "app" },
  { keys: ["Alt+Shift+↑"], action: "maximise" },
  { keys: ["Alt+Shift+↓"], action: "down" },
  {
    keys: ["Alt+Shift+←", "Alt+Shift+→"],
    action: "snap",
  },
  { keys: ["Alt+Shift+W"], action: "close" },
  {
    keys: ["Alt+Shift+Space"],
    action: "menu",
  },
  { keys: ["Mod+/"], action: "overview" },
  { keys: ["Escape"], action: "escape" },
];

/** A shortcut's keys with this platform's names, such as `⌘K` or `Ctrl+K`. */
export function keyLabel(keys: string, apple: boolean): string {
  const names = texts().keys;
  const named = keys.replace("Space", names.space);
  if (!apple)
    return named.replace("Mod", names.ctrl).replace("Shift", names.shift);
  return named
    .replaceAll("Mod+", "⌘")
    .replaceAll("Alt+", "⌥")
    .replaceAll("Shift+", "⇧");
}

const TEXT_INPUTS = new Set([
  "button",
  "checkbox",
  "color",
  "file",
  "hidden",
  "image",
  "radio",
  "range",
  "reset",
  "submit",
]);

/** Whether typing into `element` enters text, so plain shortcuts belong to it. */
export function isTextField(element: EventTarget | undefined): boolean {
  if (!(element instanceof HTMLElement)) return false;
  if (element instanceof HTMLInputElement)
    return !TEXT_INPUTS.has(element.type);
  return element instanceof HTMLTextAreaElement || element.isContentEditable;
}

const ARROWS: Record<string, wm.Point> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
};

/** Pixels per arrow press in a keyboard move or resize; 1 with Shift. */
export const ADJUST_STEP = 10;

/**
 * The shortcut `event` asks for. Alt shortcuts match the physical key (`code`), because Alt
 * changes the character on Apple keyboards; `Mod` shortcuts match the character.
 */
function actionOf(event: KeyboardEvent, apple: boolean): Action | undefined {
  const { altKey, shiftKey, ctrlKey, metaKey } = event;
  if (event.key === "F6" && !altKey && !ctrlKey && !metaKey)
    return { kind: "region", step: shiftKey ? -1 : 1 };
  const mod = apple ? metaKey && !ctrlKey : ctrlKey && !metaKey;
  if (mod && !altKey) {
    const key = event.key.toLowerCase();
    if (key === "k" && !shiftKey) return { kind: "launcher" };
    if (key === "/") return { kind: "overview" };
    return undefined;
  }
  if (!altKey || ctrlKey || metaKey) return undefined;
  if (event.code === "Backquote")
    return { kind: "cycle", step: shiftKey ? -1 : 1 };
  const digit = /^Digit([1-9])$/.exec(event.code)?.[1];
  if (digit && !shiftKey) return { kind: "app", index: Number(digit) - 1 };
  if (!shiftKey) return undefined;
  switch (event.key) {
    case "ArrowLeft":
      return { kind: "snap", zone: "left" };
    case "ArrowRight":
      return { kind: "snap", zone: "right" };
    case "ArrowUp":
      return { kind: "up" };
    case "ArrowDown":
      return { kind: "down" };
  }
  if (event.code === "KeyW") return { kind: "close" };
  if (event.code === "Space") return { kind: "menu" };
  return undefined;
}

export class ShellKeys {
  readonly #options: ShellKeysOptions;
  /** The window order when an `Alt+\`` cycle started, and the position reached in it. */
  #cycle: { readonly order: readonly string[]; index: number } | null = null;

  constructor(options: ShellKeysOptions) {
    this.#options = options;
  }

  /** Listens on `target` (the window) before anything else; returns the function that stops. */
  attach(target: Window): () => void {
    const keydown = (event: KeyboardEvent): void => {
      this.#keydown(event);
    };
    const keyup = (event: KeyboardEvent): void => {
      if (event.key === "Alt") this.#cycle = null;
    };
    const blur = (): void => {
      this.#cycle = null;
    };
    // A press anywhere ends a keyboard move or resize where it is.
    const pointerdown = (): void => {
      this.#options.windows.endAdjust(true);
    };
    target.addEventListener("keydown", keydown, { capture: true });
    target.addEventListener("keyup", keyup, { capture: true });
    target.addEventListener("blur", blur);
    target.addEventListener("pointerdown", pointerdown, { capture: true });
    return () => {
      target.removeEventListener("keydown", keydown, { capture: true });
      target.removeEventListener("keyup", keyup, { capture: true });
      target.removeEventListener("blur", blur);
      target.removeEventListener("pointerdown", pointerdown, { capture: true });
    };
  }

  #keydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.isComposing) return;
    const { windows } = this.#options;
    // A modal dialog, such as the launcher, sign-in or a module's own, owns the keyboard.
    if (modalOpen(event)) {
      windows.endAdjust(true);
      // Keeps a second Mod+K from reaching the browser's address bar.
      if (actionOf(event, this.#options.apple)?.kind === "launcher")
        event.preventDefault();
      return;
    }
    if (this.#adjust(event)) {
      consume(event);
      return;
    }
    const action = actionOf(event, this.#options.apple);
    if (!action) return;
    // F6 types nothing, and it is the way out of a field that keeps Tab.
    if (
      isTextField(event.composedPath()[0]) &&
      action.kind !== "launcher" &&
      action.kind !== "region"
    )
      return;
    if (action.kind !== "cycle") this.#cycle = null;
    windows.endAdjust(true);
    if (this.#run(action)) consume(event);
  }

  /** Plain arrow keys, Enter and Escape during a keyboard move or resize; true when handled. */
  #adjust(event: KeyboardEvent): boolean {
    const { windows } = this.#options;
    if (!windows.adjusting || event.altKey || event.ctrlKey || event.metaKey)
      return false;
    // Keys typed into a text field belong to it; typing there ends the move where it is.
    if (isTextField(event.composedPath()[0])) {
      windows.endAdjust(true);
      return false;
    }
    const arrow = ARROWS[event.key];
    if (arrow) {
      const step = event.shiftKey ? 1 : ADJUST_STEP;
      windows.adjustBy({ x: arrow.x * step, y: arrow.y * step });
    } else if (event.key === "Enter" || event.key === "Escape") {
      windows.endAdjust(event.key === "Enter");
    } else return false;
    return true;
  }

  /** Runs `action`; false when it did not apply, so the key stays with the page. */
  #run(action: Action): boolean {
    const { windows } = this.#options;
    const focused = wm.focused(windows.desktop);
    switch (action.kind) {
      case "launcher":
        this.#options.launcher();
        return true;
      case "overview":
        this.#options.overview();
        return true;
      case "cycle":
        return this.#step(action.step);
      case "region":
        this.#options.region(action.step);
        return true;
      case "app": {
        const module = this.#options.dockApps()[action.index];
        if (module) windows.open(module);
        return module !== undefined;
      }
    }
    if (!focused) return false;
    // Compact mode leaves geometry alone (design D15); closing still works.
    if (windows.compact && action.kind !== "close") return false;
    switch (action.kind) {
      case "snap":
        windows.update((d) => wm.snap(d, focused.id, action.zone));
        break;
      case "up":
        if (focused.snapped?.zone !== "maximised")
          windows.toggleMaximise(focused.id);
        break;
      case "down":
        if (focused.snapped) windows.update((d) => wm.unsnap(d, focused.id));
        else windows.minimise(focused.id);
        break;
      case "close":
        void windows.close(focused.id);
        break;
      case "menu":
        this.#options.windowMenu(focused.id);
        break;
    }
    return true;
  }

  /** Focuses the next (`1`) or previous (`-1`) window in the order the cycle started with. */
  #step(step: 1 | -1): boolean {
    const { windows } = this.#options;
    // Minimised windows stay out, so cycling past one never restores it.
    this.#cycle ??= {
      order: windows.desktop.windows
        .filter((w) => !w.minimised)
        .map((w) => w.id),
      index: 0,
    };
    const { order } = this.#cycle;
    // A window closed or minimised during the cycle is skipped.
    const usable = (id: string | undefined): boolean =>
      windows.desktop.windows.some((w) => w.id === id && !w.minimised);
    for (let n = 1; n < order.length; n++) {
      const index =
        (this.#cycle.index + n * step + n * order.length) % order.length;
      const id = order[index];
      if (id && usable(id)) {
        this.#cycle.index = index;
        windows.focus(id);
        return true;
      }
    }
    return order.some(usable);
  }
}

function modalOpen(event: KeyboardEvent): boolean {
  return (
    document.querySelector("dialog[open]") !== null ||
    event
      .composedPath()
      .some((el) => el instanceof HTMLDialogElement && el.open)
  );
}

function consume(event: KeyboardEvent): void {
  event.preventDefault();
  event.stopPropagation();
}
