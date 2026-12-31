<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { newKey, restoreNode } from "../api.ts";
  import { notesTexts } from "../texts/notes.ts";
  import type { Entry } from "./api.ts";
  import { titleOf } from "./tree.ts";
  import UndoLine from "./UndoLine.svelte";

  /** Says which note was deleted last and brings it back. */
  let {
    ctx,
    note,
    onback,
    onclose,
  }: {
    ctx: ModuleContext;
    note: Entry;
    /** The note is out of the trash; `here` when it is in its folder again. */
    onback: (here: boolean) => void;
    onclose: () => void;
  } = $props();

  const t = notesTexts();
  const title = $derived(titleOf(note.name));
  /** Kept while the server may have done it, or is not able to now. */
  let key = newKey();
  let busy = $state(false);

  async function undo(): Promise<void> {
    busy = true;
    try {
      const { name, parent } = await restoreNode(
        ctx.api,
        note.id,
        key,
        ctx.signal,
      );
      const here = parent === note.parent;
      if (!here)
        ctx.toast(
          t.deleted.elsewhere(title),
        );
      else if (name !== note.name)
        ctx.toast(
          t.deleted.renamed(title, titleOf(name)),
        );
      onback(here);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = t.problem(error);
      if (problem.status === 404) {
        ctx.toast(t.deleted.notThere(title), { kind: "error" });
        onclose();
        return;
      }
      // A refusal is kept for its key, and would be given again.
      if (problem.status < 500) key = newKey();
      ctx.toast(
        t.deleted.still(title, problem.detail ?? problem.title),
        { kind: "error" },
      );
    } finally {
      busy = false;
    }
  }
</script>

<UndoLine words={t.deleted.done(title)} {busy} onundo={() => void undo()} {onclose} />
