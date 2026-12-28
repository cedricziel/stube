/** The page's one library import: it goes on when every Photos window is closed (design D10). */
import { hashInWorker } from "@stube/upload";
import { LibraryImport } from "./library-import.ts";

export const libraryImport = new LibraryImport({ hash: hashInWorker });

const warn = (event: BeforeUnloadEvent): void => {
  event.preventDefault();
};
let warning = false;
libraryImport.subscribe(() => {
  const running = libraryImport.view.phase === "running";
  if (running === warning) return;
  warning = running;
  if (warning) window.addEventListener("beforeunload", warn);
  else window.removeEventListener("beforeunload", warn);
});
