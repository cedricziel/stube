<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Dialog, ProblemView, Spinner, Switch } from "@stube/ui";
  import { getReadScans, setReadScans, toProblem } from "./api.ts";

  let { ctx, onclose }: { ctx: ModuleContext; onclose: () => void } = $props();
  let open = $state(true);
  /** The household's setting; undefined until it has been read. */
  let on = $state<boolean>();
  let problem = $state<ProblemError>();
  let refusal = $state<string>();
  let saving = $state(false);
  let notice = $state("");

  function load(): () => void {
    const controller = new AbortController();
    problem = undefined;
    void getReadScans(ctx.api, AbortSignal.any([ctx.signal, controller.signal]))
      .then((value) => {
        on = value;
      })
      .catch((error: unknown) => {
        if (!controller.signal.aborted) problem = toProblem(error);
      });
    return () => {
      controller.abort();
    };
  }
  onMount(load);

  async function save(next: boolean): Promise<void> {
    saving = true;
    refusal = undefined;
    notice = "";
    try {
      await setReadScans(ctx.api, next, ctx.signal);
      notice = next
        ? "Reading is on. Scans are read in the background."
        : "Reading is off. The words already read are being erased.";
    } catch (error) {
      on = !next;
      refusal = `Not saved: ${toProblem(error).title}`;
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title="Read scans" {onclose}>
  <p>
    Search also finds scanned PDFs by the German or English words printed on them. Turning this off
    erases the words already read; your files stay as they are. It applies to everyone in the
    household.
  </p>
  {#if problem}
    <ProblemView {problem} onretry={load} />
  {:else if on === undefined}
    <Spinner label="Loading the setting" />
  {:else}
    <Switch label="Read scans" bind:checked={on} disabled={saving} error={refusal} onchange={save} />
  {/if}
  <p role="status">{notice}</p>
</Dialog>
