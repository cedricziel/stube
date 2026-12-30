<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { newKey, toProblem } from "../api.ts";
  import { moveNote } from "./api.ts";
  import { type MovedNote, inNotes } from "./moved.ts";
  import { titleOf } from "./tree.ts";
  import UndoLine from "./UndoLine.svelte";

  /** Says where the note went that was moved last, and takes the move back. */
  let {
    ctx,
    settle,
    moved,
    onback,
    onclose,
  }: {
    ctx: ModuleContext;
    /** Saves all that was typed; false when some of it could not be. */
    settle: () => Promise<boolean>;
    moved: MovedNote;
    onback: () => void;
    onclose: () => void;
  } = $props();

  const title = $derived(titleOf(moved.note.name));
  const words = $derived.by(() => {
    const { changed, not_changed } = moved.done;
    const said = [`${title} is in ${moved.folder} now.`];
    if (changed) said.push(`${inNotes(changed)} changed.`);
    if (not_changed) said.push(`${inNotes(not_changed)} may not work.`);
    return said.join(" ");
  });
  /** Kept while the server may have done it, or is not able to now. */
  let key = newKey();
  let busy = $state(false);

  async function undo(): Promise<void> {
    if (busy) return;
    busy = true;
    try {
      // What was typed since stays: the server puts no earlier text over a later save.
      if (!(await settle())) {
        ctx.toast(`${title} is still in ${moved.folder}, because some text is not saved yet.`, {
          kind: "error",
        });
        return;
      }
      const { note, done, alone } = moved;
      const back = await moveNote(
        ctx.api,
        note.id,
        alone
          ? { parent: note.parent, change_links: false }
          : { parent: note.parent, undo: done.changes },
        key,
        ctx.signal,
      );
      if (back.not_changed) ctx.toast(`${title} is back. ${inNotes(back.not_changed)} may not work.`);
      onback();
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = toProblem(error);
      // A refusal is kept for its key, and would be given again.
      if (problem.status < 500) key = newKey();
      ctx.toast(`${title} is still in ${moved.folder}. ${problem.detail ?? problem.title}`, {
        kind: "error",
      });
    } finally {
      busy = false;
    }
  }
</script>

<UndoLine {words} {busy} onundo={() => void undo()} {onclose} />
