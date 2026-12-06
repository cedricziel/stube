/**
 * Pointer drags for the window frame: the title bar moves a window, the edges resize it. The
 * keyboard does the same through the window menu (design D14), so these are pointer-only.
 */
import type { Attachment } from "svelte/attachments";
import { on } from "svelte/events";

export interface DragHandlers {
  /** Called on a primary-button press; return false to ignore this press. */
  start(event: PointerEvent): boolean;
  move(event: PointerEvent): void;
  /** `released` is false when the browser cancelled the drag. */
  end?(event: PointerEvent, released: boolean): void;
}

/** Captures the pointer from press to release, so the drag continues outside the element. */
export function pointerDrag(handlers: DragHandlers): Attachment<HTMLElement> {
  return (element) => {
    let active: number | null = null;
    const finish = (released: boolean) => (event: PointerEvent) => {
      if (event.pointerId !== active) return;
      active = null;
      handlers.end?.(event, released);
    };
    const offs = [
      on(element, "pointerdown", (event) => {
        if (event.button !== 0 || !handlers.start(event)) return;
        event.preventDefault();
        element.setPointerCapture(event.pointerId);
        active = event.pointerId;
      }),
      on(element, "pointermove", (event) => {
        if (event.pointerId === active) handlers.move(event);
      }),
      on(element, "pointerup", finish(true)),
      on(element, "pointercancel", finish(false)),
    ];
    return () => {
      for (const off of offs) off();
    };
  };
}
