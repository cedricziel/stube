<script lang="ts">
  import { onMount } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import {
    base,
    expand,
    request,
    type Pickup,
    type Series,
    type Target,
  } from "./agenda.ts";
  import Delete from "./Delete.svelte";
  import Editor from "./Editor.svelte";
  import type { write } from "./write.ts";
  let { ctx }: { ctx: ModuleContext } = $props();
  type Write = ReturnType<typeof write>;
  let editing = $state.raw<true | Pickup>();
  let saving = $state(false);
  let retry = $state.raw<Write>();
  async function save(change: Write) {
    const current = ++generation;
    editing = undefined;
    retry = undefined;
    saving = true;
    try {
      await request(ctx, change.path, change.init);
    } catch (error) {
      if (current !== generation) return;
      if (
        error instanceof ProblemError &&
        error.status < 500 &&
        error.status !== 409
      ) {
        rows = undefined;
        problem = error;
      } else retry = change;
      return;
    } finally {
      if (current === generation) saving = false;
    }
    if (current === generation)
      await refresh(change.init.headers["If-Match"] ? offset : 0);
  }
  type Row = Pickup & { target: Target };
  let deleting = $state.raw<Target>();
  let changed = $state<string>();
  async function deleted(
    result: "cancelled" | "deleted" | "changed" | "denied",
    denied?: ProblemError,
  ) {
    const title = deleting?.title;
    deleting = undefined;
    if (ctx.signal.aborted || result === "cancelled") return;
    if (denied) {
      generation++;
      rows = undefined;
      problem = denied;
      return;
    }
    await refresh(offset);
    if (result === "changed") changed = title;
  }
  let rows = $state.raw<Row[]>();
  let problem = $state.raw<ProblemError>();
  let unreadable = $state(0);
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
  const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
  const clock = $derived(
    new Intl.DateTimeFormat(undefined, { timeZone: zone, timeStyle: "short" }),
  );
  let generation = 0;

  async function refresh(from = 0) {
    zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    if (saving || ctx.signal.aborted) return;
    const current = ++generation;
    rows = undefined;
    problem = undefined;
    changed = undefined;
    count = 0;
    try {
      const { ids } = (await (await request(ctx, base)).json()) as {
        ids: string[];
      };
      const result: Row[] = [];
      let failed = 0;
      for (const id of ids.reverse().slice(from, from + batch)) {
        if (current !== generation) return;
        const path = base + "/" + id.slice("stube:calendar:event:".length);
        const series = (await (await request(ctx, path)).json()) as Series;
        try {
          const days = expand(series, path);
          const target = {
            title: days[0]?.title ?? "",
            path,
            etag: series.etag,
            repeats: days.length > 1 || Boolean(days[0]?.repeats),
          };
          result.push(...days.map((day) => ({ ...day, target })));
        } catch {
          failed++;
        }
      }
      if (current === generation) {
        count = ids.length;
        unreadable = failed;
        if (from !== offset || first >= result.length) first = 0;
        offset = from;
        rows = result.sort((a, b) => a.start.getTime() - b.start.getTime());
      }
    } catch (error) {
      if (current !== generation) return;
      editing = undefined;
      if (
        error instanceof ProblemError &&
        [401, 403, 404].includes(error.status)
      )
        retry = undefined;
      problem =
        error instanceof ProblemError
          ? error
          : new ProblemError(
              { title: "Could not load calendar" },
              new Response(null, { status: 503 }),
            );
    }
  }
  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=calendar")
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        ctx.toast(
          "Open Settings on the web and choose App passwords and tokens.",
          { kind: "error" },
        );
      });
  }
  onMount(() => {
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) void refresh(offset);
      focused = win.focused;
    });
    function clear() {
      generation++;
      retry = undefined;
      editing = undefined;
      saving = false;
      deleting = undefined;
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
    {#if !editing && !saving && !retry}
      {#if rows}<Button variant="primary" onclick={() => (editing = true)}>
          New event
        </Button>{/if}
      {#if !rows}<Button onclick={() => void refresh()}>Refresh</Button>{/if}
    {/if}
  </header>
  {#if editing}
    <Editor
      selected={editing === true ? undefined : editing}
      submit={(change: Write) => void save(change)}
      cancel={() => (editing = undefined)}
    />
  {:else if saving}
    <Spinner label="Saving event" />
  {:else if retry}
    {@const pending = retry}
    <p role="alert">
      Could not confirm the save. Check the calendar before starting over.
    </p>
    <Button onclick={() => void save(pending)}>Retry save</Button>
    <Button
      onclick={() => {
        retry = undefined;
        void refresh();
      }}
    >
      Reload calendar
    </Button>
  {:else if problem}
    <ProblemView {problem} />
  {:else if !rows}
    <Spinner label="Loading calendar" />
  {:else}
    <div class="summary">
      <p>Local time · {zone}</p>
      <div>
        <Button variant="quiet" onclick={connectPhone}>Connect a phone</Button>
        <Button variant="quiet" onclick={() => void refresh()}>Refresh</Button>
      </div>
    </div>
    {#if changed}
      <p role="alert">
        “{changed}” was changed in the meantime and was not deleted. Check it
        before you delete it again.
      </p>
    {/if}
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
            {#if row.day}
              <time datetime={row.day}>{date.format(row.start)}</time>
            {:else}
              <time datetime={row.start.toISOString()}>
                {format.format(row.start)} – {row.start.toDateString() ===
                row.end.toDateString()
                  ? clock.format(row.end)
                  : format.format(row.end)}
              </time>
            {/if}
            {#if row.moved}<span>Moved</span>{/if}
            {#if row.repeats}<span>Repeats</span>{/if}
            {#if row.edit}
              <Button
                variant="quiet"
                aria-label={"Move " +
                  row.title +
                  " on " +
                  format.format(row.start)}
                onclick={() => (editing = row)}
              >
                Move
              </Button>
            {/if}
            <Button
              variant="quiet"
              aria-label={"Delete " +
                row.title +
                " on " +
                (row.day ? date : format).format(row.start)}
              onclick={() => (deleting = row.target)}
            >
              Delete
            </Button>
          </li>
        {/each}
      </ol>
    {:else if !unreadable}
      <EmptyState icon="calendar" title="No shared events" />
    {/if}
    {#if unreadable}
      <p>
        {unreadable === 1
          ? "1 event cannot be shown here."
          : `${String(unreadable)} events cannot be shown here.`}
        Nothing in the calendar was changed.
      </p>
    {/if}
  {/if}
  {#if deleting}
    {#key deleting}
      <Delete {ctx} target={deleting} done={deleted} />
    {/key}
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
  .summary,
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
    margin: 0;
    list-style: none;
    padding: 0;
  }
  li {
    display: grid;
    justify-items: start;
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
