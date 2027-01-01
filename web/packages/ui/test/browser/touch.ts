import { cdp } from "vitest/browser";

interface Session {
  send: (method: string, params: object) => Promise<unknown>;
}
export const session = (): Session => cdp() as unknown as Session;

/** The browser's own touch input, at points of the browser's window. */
export const finger = (type: string, points: { x: number; y: number }[]) =>
  session().send("Input.dispatchTouchEvent", { type, touchPoints: points });

/** Turns the browser's touch screen on or off, as a phone or a mouse. */
export async function touch(enabled: boolean): Promise<void> {
  await session().send("Emulation.setTouchEmulationEnabled", {
    enabled,
    ...(enabled ? { maxTouchPoints: 1 } : {}),
  });
  await new Promise<void>((resolve) => {
    requestAnimationFrame(() => {
      resolve();
    });
  });
}

/** A point of an element as the browser's input sees it, outside the test's frame. */
export function point(
  element: Element,
  x: number,
  y: number,
): { x: number; y: number } {
  const frame = window.frameElement?.getBoundingClientRect();
  const box = element.getBoundingClientRect();
  const scale = frame ? frame.width / window.innerWidth : 1;
  return {
    x: (frame?.x ?? 0) + (box.x + box.width * x) * scale,
    y: (frame?.y ?? 0) + (box.y + box.height * y) * scale,
  };
}

/** The middle of an element as the browser's input sees it, outside the test's frame. */
export function middle(element: Element): { x: number; y: number } {
  return point(element, 0.5, 0.5);
}

/** Rests a finger on the element until its menu is open, and lifts it. */
export async function pressAndHold(element: Element): Promise<void> {
  await finger("touchStart", [middle(element)]);
  await new Promise((resolve) => setTimeout(resolve, 700));
  await finger("touchEnd", []);
}
