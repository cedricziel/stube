<script lang="ts">
  import { onMount } from "svelte";
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { Dialog, ProblemView, Spinner, Switch } from "@stube/ui";
  import { getReadScans, setReadScans, toProblem } from "./api.ts";
  import { frameTexts } from "./texts/frame.ts";

  let { ctx, onclose }: { ctx: ModuleContext; onclose: () => void } = $props();
  const w = frameTexts();
  const t = w.scans;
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
        if (!controller.signal.aborted) problem = toProblem(error, w.unread);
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
      notice = next ? t.on : t.off;
    } catch (error) {
      on = !next;
      refusal = t.notSaved(error instanceof ProblemError ? error.title : null);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={t.title} {onclose}>
  <p>
    {t.about}
  </p>
  {#if problem}
    <ProblemView {problem} onretry={load} />
  {:else if on === undefined}
    <Spinner label={t.loading} />
  {:else}
    <Switch
      label={t.title}
      bind:checked={on}
      disabled={saving}
      error={refusal}
      onchange={save}
    />
  {/if}
  <p role="status">{notice}</p>
</Dialog>
