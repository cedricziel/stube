/** The page's one upload queue: it goes on when every Photos window is closed (design D6). */
import { hashInWorker } from "@stube/upload";
import { UploadQueue } from "./upload-queue.ts";

export const uploads = new UploadQueue({ hash: hashInWorker });

const warn = (event: BeforeUnloadEvent): void => {
  event.preventDefault();
};
let warning = false;
uploads.subscribe(() => {
  if (uploads.busy === warning) return;
  warning = uploads.busy;
  if (warning) window.addEventListener("beforeunload", warn);
  else window.removeEventListener("beforeunload", warn);
});
