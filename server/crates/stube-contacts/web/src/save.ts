import { ProblemError, type ModuleContext } from "@stube/sdk";
import { local, nameOf, request, type Book } from "./api.ts";

/* eslint-disable stube/generated-client -- the address of a file for the browser to save */

/** Lets the person keep an address book as one file. Tells how it ended, if anyone knows. */
export async function saveBook(ctx: ModuleContext, book: Book) {
  const { id } = book;
  const name = nameOf(book);
  try {
    if (ctx.objects.save) {
      const { saved } = await ctx.objects.save(id);
      if (saved && !ctx.signal.aborted)
        ctx.toast(`${name} saved`, { kind: "success" });
      return;
    }
    const path = `/api/contacts/v1/books/${local(id)}/export`;
    // The browser writes the file itself, and would not say why it was refused.
    const answer = await request(ctx, path);
    await answer.body?.cancel();
    if (ctx.signal.aborted) return;
    const link = document.createElement("a");
    link.href = ctx.api.mediaUrl(path);
    link.download = `${name}${book.kind === "added" ? "" : " contacts"}.vcf`;
    link.rel = "noopener";
    link.click();
  } catch (error) {
    if (ctx.signal.aborted) return;
    const status = error instanceof ProblemError ? error.status : 0;
    const why =
      status === 401
        ? "You are signed out. Reload the page and sign in again."
        : [403, 404].includes(status)
          ? "You cannot open this address book any more."
          : ctx.objects.save
            ? "Try again, update the app, or save it from Contacts on the web."
            : "Check your connection and try again.";
    ctx.toast(`${name} could not be saved. ${why}`, { kind: "error" });
  }
}
/* eslint-enable stube/generated-client -- the end of the file */
