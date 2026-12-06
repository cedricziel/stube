/**
 * Pointer drags for the window frame: the title bar moves a window, the edges resize it. The
 * keyboard does the same through the window menu (design D14), so these are pointer-only.
 */
import type { Attachment } from "svelte/attachments";
import { on } from "svelte/events";

/** How far the pointer travels before a press becomes a drag, so clicks and double-clicks stay clicks. */
export const DRAG_THRESHOLD = 4;

export interface DragHandlers {
  /** Called on a primary-button press; return false to ignore this press. */
  start(event: PointerEvent): boolean;
  /** Called for each move once the pointer travelled `DRAG_THRESHOLD`. */
  move(event: PointerEvent): void;
  /** Called when a drag that moved ends; `released` is false when it was cancelled. */
  end?(event: PointerEvent, released: boolean): void;
}

/** Captures the pointer from press to release, so the drag continues outside the element. */
export function pointerDrag(handlers: DragHandlers): Attachment<HTMLElement> {
  return (element) => {
    let drag: { id: number; x: number; y: number; moved: boolean } | null =
      null;
    const finish = (released: boolean) => (event: PointerEvent) => {
      if (event.pointerId !== drag?.id) return;
      const { moved } = drag;
      drag = null;
      if (moved) handlers.end?.(event, released);
    };
    const offs = [
      on(element, "pointerdown", (event) => {
        if (event.button !== 0 || !handlers.start(event)) return;
        event.preventDefault();
        element.setPointerCapture(event.pointerId);
        drag = {
          id: event.pointerId,
          x: event.clientX,
          y: event.clientY,
          moved: false,
        };
      }),
      on(element, "pointermove", (event) => {
        if (event.pointerId !== drag?.id) return;
        drag.moved ||=
          Math.hypot(event.clientX - drag.x, event.clientY - drag.y) >=
          DRAG_THRESHOLD;
        if (drag.moved) handlers.move(event);
      }),
      on(element, "pointerup", finish(true)),
      on(element, "pointercancel", finish(false)),
      // Capture can end without a pointerup, for example when a modal dialog opens.
      on(element, "lostpointercapture", finish(false)),
    ];
    return () => {
      for (const off of offs) off();
    };
  };
}
