<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import FootLine from "./FootLine.svelte";
  import { clientOf, type Schemas } from "./client.ts";
  import { phonesTexts } from "./texts/phones-en.ts";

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

  type Report = Schemas["PhotosPhoneBackup"];

  let open = $state(false);
  let refresh = $state(0);
  let reports: Report[] | null = $state(null);
  let problem: ProblemError | null = $state(null);
  const words = phonesTexts();
  const date = (ms: number) =>
    new Date(ms).toLocaleString(words.locale, {
      dateStyle: "short",
      timeStyle: "short",
    });

  /** What can be said of the phones without opening the list; the list's name when nothing can. */
  let summary = $state(untrack(() => last?.summary ?? words.title));
  let attention = $state(untrack(() => last?.attention ?? false));
  /** Whether the line has had an answer; it is not shown before, so it never moves under a finger. */
  let known = $state(untrack(() => last !== undefined));
  // A change can move the line, which would close its open list; it is told after closing.
  $effect(() => {
    if (known && !open) onstatus?.({ summary, attention });
  });
  const fine = (report: Report): boolean =>
    report.completed &&
    !!report.last_completed_ms &&
    Date.now() - report.last_completed_ms < 86_400_000 &&
    report.failed === 0 &&
    report.queued === 0;
  function summarize(all: readonly Report[]): void {
    const behind = all.filter((report) => !fine(report)).length;
    attention = behind > 0;
    summary =
      all.length === 0
        ? words.title
        : behind === 0
          ? words.upToDate(all.length)
          : words.behind(behind, all.length);
  }

  async function read(request: AbortSignal): Promise<Report[]> {
    const { data } = await clientOf(api).GET("/api/photos/v1/phone-backups", {
      signal: request,
      failure: words.checkFailed,
    });
    return data.reports;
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
        summary = words.title;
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
                {
                  type: "urn:stube:problem:internal",
                  title: words.checkFailed,
                  status: 500,
                },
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
  <FootLine
    onclick={() => {
      open = true;
    }}
  >
    {summary}
  </FootLine>
{:else if variant === "button"}
  <Button
    onclick={() => {
      open = true;
    }}
  >
    {words.title}
  </Button>
{/if}
<Dialog bind:open title={words.title}>
  {#if problem}
    <ProblemView {problem} onretry={reload} />
  {:else if reports === null}
    <Spinner label={words.checking} />
  {:else if reports.length === 0}
    <EmptyState
      icon="photos"
      title={words.none}
      description={words.noneMeaning}
    />
  {:else}
    <div class="reports">
      {#each reports as report (report.device_id)}
        {const last = $derived(report.last_completed_ms)}
        <section>
          <h3>
            {words.phone(report.device_id.slice(-6), date(report.observed_ms))}
          </h3>
          {#if !report.completed}<p>{words.interrupted}</p>{/if}
          {#if !last}
            <p>{words.never}</p>
          {:else if Date.now() - last >= 86_400_000}
            <p>{words.stale(date(last))}</p>
          {:else}
            <p>{words.completed(date(last))}</p>
          {/if}
          <p>
            {words.counts(
              report.done,
              report.failed,
              report.queued,
              report.skipped,
              report.unread_shared,
            )}
          </p>
        </section>
      {/each}
      <p>{words.explain}</p>
    </div>
  {/if}
  {#snippet actions()}
    {#if reports}<Button onclick={reload}>{words.refresh}</Button>{/if}
    <Button
      onclick={() => {
        open = false;
      }}
    >
      {words.close}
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
