<script lang="ts">
  import { onMount } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import { base, expand, request, type Pickup, type Series } from "./agenda.ts";
  let { ctx }: { ctx: ModuleContext } = $props();
  let rows = $state.raw<Pickup[]>();
  let problem = $state.raw<ProblemError>();
  let offset = $state(0);
  let count = $state(0);
  const batch = 10;
  const pageSize = 40;
  let first = $state(0);
  let zone = $state(Intl.DateTimeFormat().resolvedOptions().timeZone);
  const format = $derived(
    new Intl.DateTimeFormat(undefined, {
      timeZone: zone,
      dateStyle: "medium",
      timeStyle: "short",
    }),
  );
  const clock = $derived(
    new Intl.DateTimeFormat(undefined, { timeZone: zone, timeStyle: "short" }),
  );
  let generation = 0;

  async function refresh(from = 0) {
    zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    const current = ++generation;
    rows = undefined;
    problem = undefined;
    count = 0;
    try {
      const { ids } = (await (await request(ctx, base)).json()) as {
        ids: string[];
      };
      const result: Pickup[] = [];
      for (const id of ids.reverse().slice(from, from + batch)) {
        if (current !== generation) return;
        const path = base + "/" + id.slice("stube:calendar:event:".length);
        const series = (await (await request(ctx, path)).json()) as Series;
        result.push(...expand(series));
      }
      if (current === generation) {
        count = ids.length;
        if (from !== offset || first >= result.length) first = 0;
        offset = from;
        rows = result.sort((a, b) => a.start.getTime() - b.start.getTime());
      }
    } catch (error) {
      if (current === generation)
        problem =
          error instanceof ProblemError
            ? error
            : new ProblemError(
                { title: "Could not load calendar" },
                new Response(null, { status: 503 }),
              );
    }
  }
  onMount(() => {
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) void refresh(offset);
      focused = win.focused;
    });
    function clear() {
      generation++;
      rows = undefined;
      count = 0;
      problem = undefined;
    }
    ctx.signal.addEventListener("abort", clear);
    void refresh();
    return () => {
      stop();
      ctx.signal.removeEventListener("abort", clear);
      clear();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!document.hidden) void refresh(offset);
  }}
/>
<section aria-label="Household calendar">
  <header>
    <h2>Household</h2>
    <Button onclick={() => void refresh()}>Refresh</Button>
  </header>
  {#if problem}
    <ProblemView {problem} />
  {:else if !rows}
    <Spinner label="Loading calendar" />
  {:else}
    {#if count > batch || offset}
      <nav aria-label="Shared series">
        <Button disabled={!offset} onclick={() => void refresh(offset - batch)}>
          Newer series
        </Button>
        <Button
          disabled={offset + batch >= count}
          onclick={() => void refresh(offset + batch)}
        >
          Older series
        </Button>
      </nav>
    {/if}
    {#if rows.length}
      <p>Local time · {zone}</p>
      {#if rows.length > pageSize}
        <nav aria-label="Occurrences">
          <Button disabled={!first} onclick={() => (first -= pageSize)}>
            Earlier occurrences
          </Button>
          <Button
            disabled={first + pageSize >= rows.length}
            onclick={() => (first += pageSize)}
          >
            Later occurrences
          </Button>
        </nav>
      {/if}
      <ol start={first + 1}>
        {#each rows.slice(first, first + pageSize) as row (row)}
          <li>
            <strong>{row.title}</strong>
            <time datetime={row.start.toISOString()}>
              {format.format(row.start)} – {row.start.toDateString() ===
              row.end.toDateString()
                ? clock.format(row.end)
                : format.format(row.end)}
            </time>
            {#if row.moved}<span>Moved</span>{/if}
          </li>
        {/each}
      </ol>
    {:else}
      <EmptyState icon="list" title="No shared events" />
    {/if}
  {/if}
</section>

<style>
  section {
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
  }
  header,
  nav {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  h2 {
    margin: 0;
    font: var(--type-title);
  }
  nav {
    margin-block: var(--space-3);
  }
  ol {
    list-style: none;
    padding: 0;
  }
  li {
    display: grid;
    gap: var(--space-1);
    padding-block: var(--space-3);
    border-top: 1px solid var(--line);
    overflow-wrap: anywhere;
  }
  time,
  p {
    color: var(--ink-muted);
  }
  span {
    color: var(--accent-ink);
    font: var(--type-label);
  }
</style>
