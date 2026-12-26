<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import { throwProblem } from "./timeline.ts";

  let { api, signal }: { api: ApiAccess; signal: AbortSignal } = $props();

  interface Report {
    device_id: string;
    observed_ms: number;
    last_completed_ms?: number | null;
    completed: boolean;
    done: number;
    failed: number;
    queued: number;
    skipped: number;
    unread_shared: number;
  }

  let open = $state(false);
  let refresh = $state(0);
  let reports: Report[] | null = $state(null);
  let problem: ProblemError | null = $state(null);
  const title = "Could not check phone backups";
  const date = (ms: number) =>
    new Date(ms).toLocaleString(undefined, {
      dateStyle: "short",
      timeStyle: "short",
    });

  async function load(request: AbortSignal, generation: number): Promise<void> {
    try {
      const response = await api.fetch("/api/photos/v1/phone-backups", {
        signal: request,
      });
      if (!response.ok) return await throwProblem(response, title);
      const body = (await response.json()) as { reports: Report[] };
      if (!request.aborted && generation === refresh) reports = body.reports;
    } catch (error) {
      if (!request.aborted && generation === refresh)
        problem =
          error instanceof ProblemError
            ? error
            : new ProblemError(
                { type: "urn:stube:problem:internal", title, status: 500 },
                new Response(null, { status: 500 }),
              );
    }
  }

  $effect(() => {
    reports = null;
    problem = null;
    if (!open || signal.aborted) return;
    const controller = new AbortController();
    const close = () => {
      open = false;
    };
    signal.addEventListener("abort", close);
    void load(AbortSignal.any([controller.signal, signal]), refresh);
    return () => {
      controller.abort();
      signal.removeEventListener("abort", close);
    };
  });

  function reload(): void {
    refresh += 1;
  }
</script>

<Button
  onclick={() => {
    open = true;
  }}
>
  Phone backups
</Button>
<Dialog bind:open title="Phone backups">
  {#if problem}
    <ProblemView {problem} onretry={reload} />
  {:else if reports === null}
    <Spinner label="Checking phone backups" />
  {:else if reports.length === 0}
    <EmptyState
      icon="photos"
      title="No phone reports yet"
      description="Open Backup in Stube Photos on your phone and choose Back up now."
    />
  {:else}
    <div class="reports">
      {#each reports as report (report.device_id)}
        {@const last = report.last_completed_ms}
        <section>
          <h3>
            Phone {report.device_id.slice(-6)} · {date(report.observed_ms)}
          </h3>
          {#if !report.completed}<p>Scan interrupted.</p>{/if}
          {#if !last}
            <p>No completed scan yet.</p>
          {:else if Date.now() - last >= 86_400_000}
            <p>No completed scan in 24 hours. Last completed {date(last)}.</p>
          {:else}
            <p>Scan completed {date(last)}.</p>
          {/if}
          <p>
            {report.done} backed up · {report.failed} failed · {report.queued} waiting
            · {report.skipped} skipped · {report.unread_shared} unread in shared albums
          </p>
        </section>
      {/each}
      <p>
        Only selected, accessible media count. To review missed items or retry,
        open Backup on that phone.
      </p>
    </div>
  {/if}
  {#snippet actions()}
    {#if reports}<Button onclick={reload}>Refresh</Button>{/if}
    <Button
      onclick={() => {
        open = false;
      }}
    >
      Close
    </Button>
  {/snippet}
</Dialog>

<style>
  .reports,
  section {
    display: grid;
    gap: var(--space-4);
  }
  section {
    gap: var(--space-1);
  }
  h3,
  p {
    margin: 0;
    font: var(--type-body);
  }
  h3 {
    font: var(--type-label);
  }
</style>
