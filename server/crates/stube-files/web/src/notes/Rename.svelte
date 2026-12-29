<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { onDestroy, untrack } from "svelte";
  import { newKey, toProblem } from "../api.ts";
  import NameDialog from "../NameDialog.svelte";
  import { type Entry, type Renamed, renameNote } from "./api.ts";
  import { titleOf } from "./tree.ts";

  /** Gives a note another name and says what that does to the links to it. */
  let {
    ctx,
    note,
    shared,
    suggest,
    open = $bindable(),
    onrenamed,
  }: {
    ctx: ModuleContext;
    note: Entry;
    shared: boolean;
    /** The name to begin with, in place of the present one. */
    suggest?: string | undefined;
    open: boolean;
    onrenamed: () => void;
  } = $props();

  const WAIT_MS = 300;
  const title = $derived(titleOf(note.name));
  let would = $state.raw<Renamed>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let asked = 0;
  /** One key for each name, so a second press after a lost answer renames once. */
  let sent = { name: "", alone: false, key: "" };
  /** Too many notes link here, so only the note itself can be renamed. */
  const alone = $derived(would?.too_many_links ?? false);

  $effect(() => {
    if (open) {
      if (suggest) untrack(() => { count(suggest); });
      return;
    }
    stop();
    would = undefined;
    sent = { name: "", alone: false, key: "" };
  });
  onDestroy(stop);

  function stop(): void {
    clearTimeout(timer);
    asked += 1;
  }

  const notes = (count: number): string =>
    count === 1 ? "1 note" : `${String(count)} notes`;
  const keeps = (count: number): string =>
    `${notes(count)} ${count === 1 ? "keeps" : "keep"} the old name in ${count === 1 ? "its" : "their"} links.`;

  const PART = "because you cannot open the whole notebook.";

  const description = $derived.by(() => {
    if (!would) return undefined;
    const { changed, not_changed, links_checked, too_many_links } = would;
    if (too_many_links)
      return `${notes(not_changed)} link here, too many to change. Links to the old name in ${notes(not_changed)} will stop working.`;
    if (!links_checked) return `Links to this note will not change, ${PART}`;
    const said: string[] = [];
    if (changed)
      said.push(
        `${notes(changed)} ${changed === 1 ? "links" : "link"} here and will get the new name${shared ? ", also those of other people" : ""}.`,
      );
    if (not_changed) said.push(keeps(not_changed));
    return said.join(" ") || undefined;
  });

  /** Counts while the name is typed. Without an answer the dialog works all the same. */
  function count(typed: string): void {
    stop();
    const name = typed.trim();
    if (!name || name === title) {
      would = undefined;
      return;
    }
    const mine = asked;
    timer = setTimeout(() => {
      renameNote(
        ctx.api,
        note.id,
        { name, dry_run: true },
        newKey(),
        ctx.signal,
      ).then(
        (found) => {
          if (mine === asked) would = found;
        },
        () => {
          if (mine === asked) would = undefined;
        },
      );
    }, WAIT_MS);
  }

  async function rename(name: string): Promise<void> {
    if (name === title) return;
    stop();
    const only = alone;
    const old = would?.not_changed ?? 0;
    if (sent.name !== name || sent.alone !== only)
      sent = { name, alone: only, key: newKey() };
    const done = await renameNote(
      ctx.api,
      note.id,
      only ? { name, change_links: false } : { name },
      sent.key,
      ctx.signal,
    ).catch((failure: unknown) => {
      // Sent before the count was there: the next press renames only the note.
      const problem = toProblem(failure);
      if (problem.type === "urn:stube:problem:files:too-many-links")
        count(name);
      throw failure;
    });
    if (only) {
      ctx.toast(
        `Renamed to ${titleOf(done.name)}. Links to the old name in ${notes(old)} no longer work.`,
      );
      onrenamed();
      return;
    }
    const { changed, not_changed, links_checked } = done;
    const said = [`Renamed to ${titleOf(done.name)}.`];
    if (changed)
      said.push(
        `${notes(changed)} now ${changed === 1 ? "links" : "link"} to the new name.`,
      );
    if (not_changed) said.push(keeps(not_changed));
    if (!links_checked) said.push(`Links to this note did not change, ${PART}`);
    ctx.toast(said.join(" "));
    onrenamed();
  }
</script>

<NameDialog
  bind:open
  title="Rename note"
  action={alone ? "Rename only the note" : "Rename"}
  initial={suggest ?? title}
  {description}
  oninput={count}
  submit={rename}
/>
