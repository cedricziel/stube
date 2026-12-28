<script lang="ts">
  import { onMount, tick } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, IconButton, ProblemView, Spinner } from "@stube/ui";
  import {
    base,
    expand,
    request,
    type Pickup,
    type Series,
    type Target,
  } from "./agenda.ts";
  import Day from "./Day.svelte";
  import Delete from "./Delete.svelte";
  import Editor from "./Editor.svelte";
  import EventForm from "./EventForm.svelte";
  import type { Result } from "./form.ts";
  import Month from "./Month.svelte";
  import {
    addDays,
    addMonths,
    byDay,
    dateFormat,
    today as todayIn,
    weeks,
    weekStart,
    type Occurrence,
  } from "./month.ts";
  import type { write } from "./write.ts";
  let { ctx }: { ctx: ModuleContext } = $props();
  type Write = ReturnType<typeof write> & { date: string };

  const deviceZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
  const locale = $derived(ctx.session.locale);
  const firstDay = $derived(weekStart(locale));
  let zone = $state(deviceZone());
  let today = $state(todayIn(deviceZone()));
  let selected = $state(todayIn(deviceZone()));
  const name = $derived(
    dateFormat(locale, { month: "long", year: "numeric" })(selected),
  );

  let events = $state.raw<Map<string, Occurrence[]>>();
  /** The first day in view that `events` is about. */
  let loaded = $state<string>();
  let incomplete = $state(false);
  let problem = $state.raw<ProblemError>();
  /** The form for a new event is open. */
  let creating = $state(false);
  let editing = $state.raw<Pickup>();
  let root = $state<HTMLElement>();
  let saving = $state(false);
  let retry = $state.raw<Write>();
  let deleting = $state.raw<Target>();
  let notice = $state<string>();
  let generation = 0;

  /** Everything that a person without access must not see any more. */
  function clear() {
    generation++;
    events = undefined;
    loaded = undefined;
    incomplete = false;
    creating = false;
    editing = undefined;
    deleting = undefined;
    notice = undefined;
    saving = false;
  }

  async function load(from: string, to: string) {
    const found: Occurrence[] = [];
    let missing = false;
    let cursor: string | null = null;
    // Six weeks with more days than this are not readable anyway.
    for (let page = 0; page < 20; page++) {
      const query = new URLSearchParams({
        from,
        to,
        time_zone: zone,
        limit: "200",
        ...(cursor ? { cursor } : {}),
      });
      const answer = (await (
        await request(ctx, "/api/calendar/v1/occurrences?" + query.toString())
      ).json()) as {
        items: Occurrence[];
        next_cursor: string | null;
        incomplete: boolean;
      };
      found.push(...answer.items);
      missing ||= answer.incomplete;
      cursor = answer.next_cursor;
      if (!cursor) break;
    }
    return {
      days: byDay(found, from, to),
      missing: missing || cursor !== null,
    };
  }

  /** Loads the month of the chosen day. What was loaded before stays until the answer. */
  async function refresh() {
    // What a person has typed is not thrown away by a refresh.
    if (saving || creating || ctx.signal.aborted) return;
    const now = deviceZone();
    if (now !== zone) {
      zone = now;
      loaded = undefined;
    }
    today = todayIn(zone);
    const current = ++generation;
    const view = weeks(selected, firstDay).flat();
    const from = view[0] ?? selected;
    if (from !== loaded) events = undefined;
    problem = undefined;
    notice = undefined;
    try {
      const { days, missing } = await load(
        from,
        addDays(view.at(-1) ?? from, 1),
      );
      if (current !== generation) return;
      events = days;
      loaded = from;
      incomplete = missing;
    } catch (error) {
      if (current !== generation) return;
      clear();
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

  function choose(day: string) {
    const moved = day.slice(0, 7) !== selected.slice(0, 7);
    selected = day;
    if (moved) void refresh();
  }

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
        clear();
        problem = error;
      } else retry = change;
      return;
    } finally {
      if (current === generation) saving = false;
    }
    if (current !== generation) return;
    selected = change.date;
    await refresh();
  }

  async function created(result: Result, about?: string | ProblemError) {
    creating = false;
    if (about instanceof ProblemError) {
      clear();
      problem = about;
      return;
    }
    if (about) selected = about;
    const loading = refresh();
    await tick();
    root?.querySelector<HTMLElement>("[data-new] button")?.focus();
    await loading;
    if (result === "saved" && !problem) ctx.toast("Event saved");
  }

  const path = (event: Occurrence) =>
    base + "/" + event.id.slice("stube:calendar:event:".length);

  /** Moving one day is only possible for the plain weekly events that this page makes. */
  async function move(event: Occurrence) {
    const current = generation;
    notice = undefined;
    try {
      const series = (await (await request(ctx, path(event))).json()) as Series;
      if (current !== generation) return;
      const start = new Date(event.start).getTime();
      const day = expand(series, path(event)).find(
        (day) => day.start.getTime() === start,
      );
      if (day?.edit) editing = day;
      else
        notice = `“${event.title}” cannot be moved here. Change it on your phone.`;
    } catch (error) {
      if (current !== generation) return;
      if (error instanceof ProblemError && [401, 403].includes(error.status)) {
        clear();
        problem = error;
      } else notice = `Could not open “${event.title}”. Refresh and try again.`;
    }
  }

  async function deleted(
    result: "cancelled" | "deleted" | "changed" | "denied",
    denied?: ProblemError,
  ) {
    const title = deleting?.title ?? "";
    deleting = undefined;
    if (ctx.signal.aborted || result === "cancelled") return;
    if (denied) {
      clear();
      problem = denied;
      return;
    }
    await refresh();
    if (result === "changed")
      notice = `“${title}” was changed in the meantime and was not deleted. Check it before you delete it again.`;
  }

  onMount(() => {
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) void refresh();
      focused = win.focused;
    });
    function end() {
      clear();
      retry = undefined;
      problem = undefined;
    }
    ctx.signal.addEventListener("abort", end);
    void refresh();
    return () => {
      stop();
      ctx.signal.removeEventListener("abort", end);
      end();
    };
  });
</script>

<svelte:document
  onvisibilitychange={() => {
    if (!document.hidden) void refresh();
  }}
/>
<section bind:this={root} aria-label="Household calendar">
  {#if creating}
    <EventForm
      {ctx}
      day={selected}
      {zone}
      done={(result: Result, about?: string | ProblemError) =>
        void created(result, about)}
    />
  {:else if editing}
    <Editor
      selected={editing}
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
  {:else}
    <header>
      <h2 aria-live="polite">{name}</h2>
      <div class="actions">
        <IconButton
          icon="chevron-left"
          label="Previous month"
          onclick={() => {
            choose(addMonths(selected, -1));
          }}
        />
        <Button
          onclick={() => {
            today = todayIn(zone);
            choose(today);
          }}
        >
          Today
        </Button>
        <IconButton
          icon="chevron-right"
          label="Next month"
          onclick={() => {
            choose(addMonths(selected, 1));
          }}
        />
      </div>
      <div class="actions">
        {#if !problem}
          <Button variant="quiet" onclick={connectPhone}>
            Connect a phone
          </Button>
        {/if}
        <Button variant="quiet" onclick={() => void refresh()}>Refresh</Button>
        {#if !problem}
          <span data-new>
            <Button variant="primary" onclick={() => (creating = true)}>
              New event
            </Button>
          </span>
        {/if}
      </div>
    </header>
    {#if problem}
      <ProblemView {problem} />
    {:else}
      <p class="about">Household · Local time · {zone}</p>
      {#if notice}<p role="alert">{notice}</p>{/if}
      {#if incomplete}
        <p role="status">
          Some events are missing here. They need too much work or cannot be
          read. Nothing in the calendar was changed.
        </p>
      {/if}
      <div class="view" aria-busy={!events}>
        <Month
          {selected}
          {today}
          {firstDay}
          {locale}
          {events}
          {choose}
          label={name}
        />
        <div class="day">
          <h3>{dateFormat(locale, { dateStyle: "full" })(selected)}</h3>
          {#if !events}
            <Spinner label="Loading calendar" />
          {:else}
            <Day
              day={selected}
              {locale}
              {zone}
              events={events.get(selected) ?? []}
              move={(event: Occurrence) => void move(event)}
              remove={(event: Occurrence) =>
                (deleting = {
                  title: event.title || "Untitled",
                  path: path(event),
                  etag: event.etag,
                  repeats: event.repeats,
                })}
            />
          {/if}
        </div>
      </div>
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
    container: calendar / inline-size;
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
  }
  header,
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  h2,
  h3 {
    margin: 0;
  }
  h2 {
    flex: 1 1 auto;
    font: var(--type-title);
  }
  h3 {
    margin-bottom: var(--space-2);
    font: var(--type-heading);
  }
  p {
    margin-block: var(--space-2);
  }
  .about {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .view {
    display: grid;
    gap: var(--space-4);
  }
  @container calendar (inline-size >= 860px) {
    .view {
      grid-template-columns: minmax(0, 1fr) 18rem;
      align-items: start;
    }
  }
  @container calendar (inline-size < 560px) {
    header {
      justify-content: space-between;
    }
  }
</style>
