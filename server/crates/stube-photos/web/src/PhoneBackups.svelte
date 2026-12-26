<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import { throwProblem } from "./timeline.ts";

  let {
    api,
    signal,
    variant = "button",
    last,
    onstatus,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** `line`: a quiet line that says how the phones are, for the foot of the sidebar. */
    variant?: "button" | "line";
    /** What the line said before it moved; it starts from this. */
    last?: PhoneStatus | undefined;
    /** Told what the line says, and whether a phone needs a look; never while the list is open. */
    onstatus?: ((status: PhoneStatus) => void) | undefined;
  } = $props();

  interface PhoneStatus {
    readonly summary: string;
    readonly attention: boolean;
  }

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

  /** What can be said of the phones without opening the list; "Phone backups" when nothing can. */
  let summary = $state(untrack(() => last?.summary ?? "Phone backups"));
  let attention = $state(untrack(() => last?.attention ?? false));
  // A change can move the line, which would close its open list; it is told after closing.
  /** Whether the line has had an answer; it is not shown before, so it never moves under a finger. */
  let known = $state(untrack(() => last !== undefined));
  $effect(() => {
    if (known && !open) onstatus?.({ summary, attention });
  });
  const fine = (report: Report): boolean =>
    report.completed &&
    !!report.last_completed_ms &&
    Date.now() - report.last_completed_ms < 86_400_000 &&
    report.failed === 0 &&
    report.queued === 0;
  const phones = (n: number): string => (n === 1 ? "1 phone" : `${String(n)} phones`);
  function summarize(all: readonly Report[]): void {
    const behind = all.filter((report) => !fine(report)).length;
    attention = behind > 0;
    summary =
      all.length === 0
        ? "Phone backups"
        : behind === 0
          ? `${phones(all.length)} up to date`
          : `${String(behind)} of ${phones(all.length)} need${behind === 1 ? "s" : ""} a look`;
  }

  async function read(request: AbortSignal): Promise<Report[]> {
    const response = await api.fetch("/api/photos/v1/phone-backups", { signal: request });
    if (!response.ok) return throwProblem(response, title);
    return ((await response.json()) as { reports: Report[] }).reports;
  }

  onMount(() => {
    if (variant !== "line") return;
    const check = async (): Promise<boolean> => {
      try {
        summarize(await read(signal));
        known = true;
        return true;
      } catch {
        // Nothing is claimed about phones that could not be asked about.
        summary = "Phone backups";
        attention = false;
        known = true;
        return signal.aborted;
      }
    };
    void check();
    return keepFresh(check, LIST_MS);
  });

  async function load(request: AbortSignal, generation: number): Promise<void> {
    try {
      const found = await read(request);
      if (request.aborted || generation !== refresh) return;
      reports = found;
      summarize(found);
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

{#if variant === "line" && known}
  <button
    type="button"
    class="line"
    onclick={() => {
      open = true;
    }}>{summary}</button
  >
{:else if variant === "button"}
  <Button
    onclick={() => {
      open = true;
    }}
  >
    Phone backups
  </Button>
{/if}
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
  .line {
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    text-align: start;
    cursor: pointer;
  }
  .line:hover {
    background: var(--surface-hover);
  }
  .line:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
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
