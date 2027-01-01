/**
 * An iPhone tells about a key twice: as the key, and a little later as what it does to the text. The
 * editor waits 50 ms for the second and then does it itself. On a page that is stuck the second
 * comes after that, and one Enter would make two lines, or one Backspace delete two signs.
 */
import type { Extension } from "@codemirror/state";
import { type EditorView, ViewPlugin } from "@codemirror/view";

const KEYS: Readonly<Record<string, string>> = {
  insertParagraph: "Enter",
  insertLineBreak: "Enter",
  deleteContentBackward: "Backspace",
  deleteContentForward: "Delete",
};
/** How long after the editor's own turn the phone's one still belongs to the same key. */
const LATE_MS = 1000;

/** The same test as the editor's, which it does not export. */
const phone = (): boolean =>
  navigator.vendor.includes("Apple Computer") &&
  (/Mobile\/\w+/.test(navigator.userAgent) || navigator.maxTouchPoints > 2);

/** Lets every key of an iPhone count once. */
export function once(): Extension {
  if (!phone()) return [];
  return ViewPlugin.define(({ contentDOM }: EditorView) => {
    /** The key the editor did itself, and that the phone has not told about yet. */
    let owed: { key: string; at: number } | undefined;
    /** What the phone did for the key that is down. */
    let told: string | undefined;
    const off = new AbortController();
    // Not the editor's own events: it keeps the real keys to itself.
    contentDOM.addEventListener(
      "keydown",
      (event) => {
        const { key } = event;
        // The editor marks the keys it makes. A real one begins anew, so that none is ever lost.
        const made =
          "synthetic" in event &&
          Object.values(KEYS).includes(key) &&
          told !== key;
        owed = made ? { key, at: performance.now() } : undefined;
        told = undefined;
      },
      { capture: true, signal: off.signal },
    );
    contentDOM.addEventListener(
      "beforeinput",
      (event) => {
        const key = KEYS[event.inputType];
        const late =
          key !== undefined &&
          owed?.key === key &&
          performance.now() - owed.at < LATE_MS;
        if (late) event.preventDefault();
        else told = key;
        owed = undefined;
      },
      { capture: true, signal: off.signal },
    );
    return {
      destroy: () => {
        off.abort();
      },
    };
  });
}
