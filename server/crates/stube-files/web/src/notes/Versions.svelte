<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import { Formats } from "../format.ts";
  import type { Entry } from "./api.ts";
  import { titleOf } from "./tree.ts";
  import { versionsTexts } from "../texts/versions.ts";

  /** The versions of a note, as Files lists them. */
  let {
    ctx,
    note,
    open = $bindable(),
    onrestored,
  }: {
    ctx: ModuleContext;
    note: Entry;
    open: boolean;
    onrestored: () => void;
  } = $props();

  const t = versionsTexts();
  const formats = untrack(
    () => new Formats(ctx.session.locale, ctx.session.timeZone),
  );
</script>

<Dialog bind:open title={t.title} description={titleOf(note.name)}>
  {#if open}
    {#await import("../SaveHistory.svelte")}
      <Spinner label={t.loading} />
    {:then { default: SaveHistory }}
      <SaveHistory
        {ctx}
        {formats}
        id={note.id}
        name={titleOf(note.name)}
        refresh={onrestored}
        alone
      />
    {:catch}
      <p role="status">{t.problems.unread}</p>
    {/await}
  {/if}
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {t.close}
    </Button>
  {/snippet}
</Dialog>
