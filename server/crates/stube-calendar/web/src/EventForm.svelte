<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Checkbox,
    Dialog,
    MenuButton,
    Select,
    TextField,
    tooOldToRepeat,
    unanswered,
    zoomedIn,
  } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import {
    alsoFor,
    audience,
    FORM,
    lost as lostOne,
    read,
    signedOut,
    type Calendar,
    type Opened,
    type Outcome,
  } from "./api.ts";
  import { clientOf, local, newKey } from "./client.ts";
  import Choose from "./Choose.svelte";
  import Delete from "./Delete.svelte";
  import {
    changesOf,
    check,
    draftOf,
    emptyDraft,
    fieldsOf,
    inWords,
    dayAt,
    movedTo,
    startOn,
    zoneName,
    type Draft,
    type Problems,
    type Result,
  } from "./form.ts";
  import { dateFormat } from "./month.ts";
  import Move from "./Move.svelte";
  import Reminders from "./Reminders.svelte";
  import RepeatFields from "./RepeatFields.svelte";

  let {
    ctx,
    day,
    start,
    zone,
    places,
    opened: first,
    lost,
    done,
  }: {
    ctx: ModuleContext;
    /** The day that a new event starts on. */
    day: string;
    /** The time that it starts at, such as "13:30", if the person chose one. */
    start?: string | undefined;
    /** The time zone of this device. */
    zone: string;
    /** The calendars of this person, their own first. */
    places: Calendar[];
    /** The event to change. Without it the form makes a new one. */
    opened?: Opened | undefined;
    /** The page behind the form found out that the sign-in ended. */
    lost: boolean;
    /** `saved` names the day to show, `denied` the problem that ended the access. */
    /** `calendar` is the ID of the one that the event is in now, and `id` its own there. */
    done: (
      result: Result,
      about?: string | ProblemError,
      calendar?: string,
      id?: string,
    ) => void;
  } = $props();

  let opened = $state.raw(untrack(() => first));
  const draftNow = (): Draft =>
    opened?.event
      ? draftOf(opened.event, zone)
      : emptyDraft(day, zone, start ?? startOn(day, zone));
  /** What the form showed first. Only what differs from it is sent. */
  let before = $state.raw(untrack(draftNow));
  let draft = $state(untrack(draftNow));
  let problems = $state.raw<Problems>({});
  /** The server's answer to a save that it refused. */
  let refused = $state<string>();
  let choosingZone = $state(false);
  let sending = $state(false);
  let failed = $state(false);
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<{
    send: (api: ReturnType<typeof clientOf>) => Promise<{ data: { id: string } }>;
    started: number;
  }>();
  /** So many days that were changed one by one would be lost. */
  let losing = $state(0);
  let deleting = $state(false);
  /** The calendar that the event would move to. */
  let moving = $state.raw<Calendar>();
  /** The deletion or move was sent and is not answered yet. */
  let removing = $state(false);
  /** Someone else was faster. What this person had typed, in words. */
  let newer = $state.raw<{
    typed: [string, string][];
    asked: string;
    /** The person saved without entering anything again. */
    idle?: boolean;
  }>();
  /** The event is not there any more. What this person had typed, in words. */
  let gone = $state.raw<[string, string][]>();
  /** This page has no sign-in any more. */
  let out = $state(untrack(() => lost));
  /** Whether what was typed may be thrown away. Waits for the person. */
  let leaving = $state.raw<(discard: boolean) => void>();
  /** The calendars that an event can go to. */
  const targets = $derived(places.filter(({ can_change }) => can_change));
  /** Where the event is, or where a new one goes. */
  let chosen = $state(untrack(() => first?.calendar ?? targets[0]?.id ?? ""));
  const place = $derived(places.find(({ id }) => id === chosen));
  /** The calendars that the whole event can move to. */
  const others = $derived(
    opened?.recurrence === null
      ? targets.filter(({ id }) => id !== chosen)
      : [],
  );
  let form = $state<HTMLFormElement>();
  let heading = $state<HTMLElement>();

  const locale = $derived(ctx.session.locale);
  const locked = $derived(sending || unconfirmed !== undefined);
  /** One day of a repeating event is open. */
  const one = $derived(opened?.repeats === true && opened.recurrence !== null);
  const inFull = $derived(dateFormat(locale, { dateStyle: "full" }));
  const zones = $derived(
    [
      ...new Set([
        ...(draft.zone ? [draft.zone] : []),
        zone,
        "UTC",
        ...Intl.supportedValuesOf("timeZone"),
      ]),
    ]
      .sort()
      .map((value) => ({ value, label: value.replaceAll("_", " ") })),
  );
  const clockName = (zone: string | undefined) =>
    zoneName(zone) + (zone ? " time" : "");
  /** The draft that the person gave up. Only what is typed after that counts. */
  let discarded = $state<string>();
  const typed = $derived(
    JSON.stringify(draft) !== discarded &&
      (JSON.stringify(draft) !== JSON.stringify(before) ||
        !!newer?.typed.length),
  );
  $effect(() => {
    if (lost) out = true;
  });

  function mayLeave() {
    if (!typed) return Promise.resolve(true);
    leaving?.(false);
    return new Promise<boolean>((resolve) => {
      leaving = (discard) => {
        leaving = undefined;
        if (discard) discarded = JSON.stringify(draft);
        resolve(discard);
      };
    });
  }

  /** The height of the line with Save. */
  let bar = $state(0);
  /** How much of the page a keyboard covers. In Hub the page is smaller instead. */
  let covered = $state(0);
  /** What is left of the page. */
  let room = $state(0);
  /** In a narrow window Save stays in view, unless large text makes it take the page. */
  const pinned = $derived(bar * 3 <= room);

  async function measure() {
    const page = form?.parentElement?.getBoundingClientRect();
    if (!page) return;
    const seen = window.visualViewport;
    // A person who zooms in moves about in the page themselves.
    const end =
      seen && !zoomedIn(seen)
        ? Math.min(page.bottom, seen.offsetTop + seen.height)
        : page.bottom;
    const before = room;
    covered = Math.max(0, page.bottom - end);
    room = end - page.top;
    if (room >= before) return;
    await tick();
    const inside = form?.getRootNode() as Document | ShadowRoot | undefined;
    const field = inside?.activeElement;
    if (field && form?.contains(field)) field.scrollIntoView({ block: "nearest" });
  }
  onMount(() => {
    const page = form?.parentElement;
    if (!page) return;
    const again = () => void measure();
    const size = new ResizeObserver(again);
    size.observe(page);
    const seen = window.visualViewport;
    seen?.addEventListener("resize", again);
    seen?.addEventListener("scroll", again);
    again();
    return () => {
      size.disconnect();
      seen?.removeEventListener("resize", again);
      seen?.removeEventListener("scroll", again);
    };
  });

  onMount(() => {
    // An event is read first. The keyboard of a phone would cover it.
    if (opened) heading?.focus();
    else form?.querySelector("input")?.focus();
    const offs = [
      ctx.window.onBeforeClose(mayLeave),
      // On a phone, and in Hub, Back goes to the route before the form.
      ctx.onRouteChange(({ path }) => {
        if (path === FORM) return;
        const asking =
          deleting || moving !== undefined || losing > 0 || leaving !== undefined;
        if (!typed && !sending && !asking) {
          done("closed");
          return;
        }
        ctx.navigate(FORM);
        if (sending || removing) return;
        if (asking) {
          // Back closes the question first, as Escape does.
          deleting = false;
          moving = undefined;
          losing = 0;
          leaving?.(false);
        } else
          void mayLeave().then((discard) => {
            if (discard) done("closed");
          });
      }),
    ];
    return () => {
      for (const off of offs) off();
      leaving?.(false);
    };
  });

  /** Where the server says that something is wrong, by the field that shows it. */
  const pointers: Record<Exclude<keyof Problems, "reminders">, string> = {
    title: "/title",
    start: "/start",
    end: "/end",
    repeat: "/repeat",
    interval: "/repeat/interval",
    until: "/repeat/until",
    count: "/repeat/count",
  };
  function refusal(answer: ProblemError) {
    const found: Problems = {};
    const others: string[] = [];
    for (const { pointer, detail } of answer.errors) {
      const field = (Object.keys(pointers) as (keyof typeof pointers)[]).find(
        (field) => pointers[field] === pointer,
      );
      if (field) found[field] = detail;
      else others.push(detail);
    }
    problems = found;
    refused =
      others.length || !answer.errors.length
        ? `${answer.title}. ${others.join(" ") || (answer.detail ?? "Nothing was saved.")}`
        : undefined;
  }

  async function showProblem() {
    await tick();
    const wrong = form?.querySelector<HTMLElement>('[aria-invalid="true"]');
    (wrong ?? form?.querySelector<HTMLElement>('[role="alert"]'))?.focus();
  }

  async function chooseZone() {
    choosingZone = true;
    await tick();
    form?.querySelector<HTMLElement>("[data-zone] [role=combobox]")?.focus();
  }

  /** The save of what the form shows now, which can be sent again as it is. */
  function prepare(discard: boolean): NonNullable<typeof unconfirmed> {
    const started = Date.now();
    const key = newKey();
    if (!opened) {
      const body = { calendar: chosen, ...fieldsOf(draft) };
      const params = { header: key };
      return {
        started,
        send: (api) => api.POST("/api/calendar/v1/events", { params, body }),
      };
    }
    const body = {
      ...changesOf(before, draft),
      ...(opened.recurrence === null
        ? {}
        : { recurrence_id: opened.recurrence }),
      ...(discard ? { discard_changed_days: true } : {}),
    };
    const params = {
      path: { id: local(opened.id) },
      header: { ...key, "If-Match": opened.etag },
    };
    return {
      started,
      send: (api) =>
        api.PATCH("/api/calendar/v1/events/{id}", { params, body }),
    };
  }

  /** What was typed, also before an earlier conflict. */
  const words = () => [
    ...new Map([...(newer?.typed ?? []), ...inWords(before, draft, locale)]),
  ];

  async function focusAlert() {
    await tick();
    form?.querySelector<HTMLElement>('[role="alert"]')?.focus();
  }

  /** Shows the event as it is now, and what the person has to enter again. */
  async function reload(asked: "saved" | "moved" | "deleted") {
    if (!opened) return;
    const typed = words();
    opened = await read(ctx, opened);
    before = draftNow();
    draft = draftNow();
    problems = {};
    newer = { typed, asked };
    void focusAlert();
  }

  async function save(discard = false) {
    if (sending) return;
    failed = false;
    refused = undefined;
    out = false;
    if (!opened && unconfirmed && tooOldToRepeat(unconfirmed.started)) {
      // It would make a second event when the first save had worked.
      unconfirmed = undefined;
      refused =
        "This save is too old to repeat, and may have worked. Look for the event in the calendar before you save again.";
      return void showProblem();
    }
    if (!unconfirmed) {
      problems = check(draft, opened && before);
      if (Object.keys(problems).length) return void showProblem();
      if (opened && !Object.keys(changesOf(before, draft)).length) {
        if (!newer) done("closed");
        else {
          newer = { ...newer, idle: true };
          await focusAlert();
        }
        return;
      }
    }
    // A first attempt that was lost may have been made, whatever the next one answers.
    const again = unconfirmed !== undefined;
    let id: string | undefined;
    const change = { made: false };
    sending = true;
    try {
      const sent = unconfirmed ?? prepare(discard);
      unconfirmed = sent;
      const api = clientOf(ctx, ({ ok }) => (change.made = ok));
      ({ id } = (await sent.send(api)).data);
    } catch (error) {
      if (ctx.signal.aborted) {
        sending = false;
        return;
      }
      // The change is made, also when nobody can read the answer.
      if (!change.made) {
        sending = false;
        if (signedOut(error)) {
          if (!again) unconfirmed = undefined;
          out = true;
          await focusAlert();
        } else await answer(error);
        return;
      }
    }
    // A series is shown where the person was. Its first day may be long ago.
    const stays =
      opened && ((opened.repeats && !one) || !changesOf(before, draft).start);
    done("saved", stays ? undefined : dayAt(draft, zone), chosen, id);
  }

  /** `target` is the calendar that the event would have moved to. */
  async function answer(error: unknown, target?: Calendar) {
    const problem = error instanceof ProblemError ? error : undefined;
    const status = problem?.status ?? 0;
    const lost = Number(problem?.extensions["changed_days"] ?? 0);
    if (signedOut(error)) {
      out = true;
      await focusAlert();
    } else if (status === 404 && opened) {
      unconfirmed = undefined;
      const typed = words();
      if (!typed.length) done("gone");
      else {
        gone = typed;
        await focusAlert();
      }
    } else if (problem && [401, 403, 404].includes(status)) {
      // The share of one calendar may have ended, or allow less now.
      const one = await lostOne(ctx, place, target);
      if (ctx.signal.aborted) return;
      if (!one) {
        done("denied", problem);
        return;
      }
      unconfirmed = undefined;
      refused = `You cannot change events in ${one.name} any more, so nothing was saved.`;
      void showProblem();
    } else if (status === 409 && lost > 0) {
      unconfirmed = undefined;
      losing = lost;
    } else if (status === 412) {
      unconfirmed = undefined;
      sending = true;
      try {
        await reload("saved");
      } catch (error) {
        // The draft stays, and the next save asks again.
        const status = error instanceof ProblemError ? error.status : 0;
        if ([401, 403, 404].includes(status)) await answer(error);
        else {
          failed = true;
          void showProblem();
        }
      } finally {
        sending = false;
      }
    } else if (problem && !unanswered(problem)) {
      unconfirmed = undefined;
      refusal(problem);
      void showProblem();
    } else {
      failed = true;
      void showProblem();
    }
  }

  async function confirmed(
    what: "moved" | "deleted",
    result: Outcome,
    denied?: ProblemError,
    id?: string,
  ) {
    const target = moving;
    deleting = false;
    moving = undefined;
    if (ctx.signal.aborted || result === "cancelled") return;
    if (result === "done") {
      done(what, undefined, target?.id, id);
      return;
    }
    try {
      if (denied && !(what === "moved" && denied.status === 404)) throw denied;
      await reload(what);
      if (!denied || !target) return;
      // The event is still there, so the other calendar is not.
      newer = undefined;
      refused = `You cannot use ${target.name} any more, so nothing was moved.`;
      await focusAlert();
    } catch (error) {
      await answer(error, target);
    }
  }
</script>

<!-- Back in a desktop browser leaves the whole page. -->
<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (typed) event.preventDefault();
  }}
/>
<form
  bind:this={form}
  novalidate
  aria-labelledby="event-form-title"
  class:pinned
  onfocusin={({ target }) => {
    // The browser brings only the line with the cursor into view.
    if (target instanceof HTMLTextAreaElement)
      target.scrollIntoView({ block: "nearest" });
  }}
  style:--bar="{bar}px"
  style:--covered="{covered}px"
  onsubmit={(event) => {
    event.preventDefault();
    void save();
  }}
>
  <div class="about">
    <h2 id="event-form-title" bind:this={heading} tabindex="-1">
      {opened ? opened.title : "New event"}
    </h2>
    {#if opened && one}
      <p class="scope">Only {inFull(opened.day)}</p>
    {:else if opened?.repeats}
      <p class="scope">
        All days of this event. The dates are of the first one.
      </p>
    {/if}
  </div>
  {#snippet entered(words: [string, string][])}
    {#if words.length}
      <p>You had entered:</p>
      <dl>
        {#each words as [name, text] (name)}
          <dt>{name}</dt>
          <dd>{text}</dd>
        {/each}
      </dl>
    {/if}
  {/snippet}
  {#if gone}
    <div role="alert" class="newer" tabindex="-1">
      <p>
        {one
          ? "This event is not on that day any more"
          : "This event is not in the calendar any more"}, so nothing was saved.
      </p>
      {@render entered(gone)}
    </div>
  {:else if newer}
    <div role="alert" class="newer" tabindex="-1">
      <p>
        Someone else changed this event in the meantime, so nothing was
        {newer.asked}. This is the newer version.
      </p>
      {@render entered(newer.typed)}
      {#if newer.idle}
        <p>
          Nothing is changed yet. Enter it again and save, or choose Cancel to
          keep the newer version.
        </p>
      {/if}
    </div>
  {/if}
  {#snippet calendar()}
    <div class="calendar">
      {#if !opened && targets.length > 1}
        <Choose
          label="Calendar"
          places={targets}
          disabled={locked}
          bind:value={chosen}
        />
      {/if}
      <p class="audience">
        {#if opened}<b>{place?.name}.</b>{/if}
        {audience(place, "this event")}
      </p>
      {#if others[0]}
        {@const only = others.length === 1 ? others[0] : undefined}
        <div class="move">
          {#if only !== undefined || locked || typed}
            <Button
              size="sm"
              disabled={locked || typed}
              onclick={() => (moving = only)}
            >
              Move to {only?.name ?? "…"}
            </Button>
          {:else}
            <MenuButton
              size="sm"
              label="Move to …"
              items={others.map((other) => ({
                id: other.id,
                label: other.name,
                onselect: () => (moving = other),
              }))}
            />
          {/if}
          {#if typed}
            <span class="audience">Save your changes before you move it.</span>
          {/if}
        </div>
      {/if}
    </div>
  {/snippet}
  {#if gone}{:else if opened && !opened.event}
    <p>
      Stube cannot show the details of this event. Change it in the app that
      made it. You can delete it here.
    </p>
    {@render calendar()}
  {:else}
    <fieldset disabled={locked}>
      <TextField
        label="Title"
        bind:value={draft.title}
        required
        maxlength={255}
        autocomplete="off"
        error={problems.title}
      />
      <Checkbox label="All day" bind:checked={draft.allDay} disabled={locked} />
      <div class="moment">
        <TextField
          label={draft.allDay ? "First day" : "Starts on"}
          type="date"
          min="1800-01-01"
          max="2200-12-31"
          required
          bind:value={
            () => draft.startDay,
            (day) => (draft = movedTo(draft, day, draft.startTime))
          }
          error={problems.start}
        />
        {#if !draft.allDay}
          <TextField
            label="Starts at"
            type="time"
            required
            bind:value={
              () => draft.startTime,
              (time) => (draft = movedTo(draft, draft.startDay, time))
            }
          />
        {/if}
      </div>
      <div class="moment">
        <TextField
          label={draft.allDay ? "Last day" : "Ends on"}
          type="date"
          min="1800-01-01"
          max="2200-12-31"
          required
          bind:value={draft.endDay}
          error={problems.end}
        />
        {#if !draft.allDay}
          <TextField
            label="Ends at"
            type="time"
            required
            bind:value={draft.endTime}
          />
        {/if}
      </div>
      {#if !draft.allDay}
        {#if choosingZone}
          <div data-zone>
            <Select
              label="Time zone"
              options={zones}
              disabled={locked}
              bind:value={
                () => draft.zone,
                (zone) => {
                  draft.zone = zone;
                  draft.endZone = zone;
                }
              }
            />
          </div>
        {:else}
          <p class="zone">
            <span>
              {#if draft.zone === draft.endZone}
                {clockName(draft.zone)}
              {:else}
                Starts in {clockName(draft.zone)}, ends in {zoneName(
                  draft.endZone,
                )}
              {/if}
            </span>
            <Button variant="quiet" size="sm" onclick={chooseZone}>
              Change time zone
            </Button>
          </p>
        {/if}
      {/if}
      {@render calendar()}
      {#if !one && !opened?.recurrence}
        <RepeatFields
          bind:draft
          {problems}
          {locked}
          {locale}
          custom={before.repeat === "custom"}
        />
      {/if}
      <Reminders
        bind:draft
        {problems}
        {locked}
        {locale}
        {place}
        own={opened && changesOf(before, draft).reminders ? opened.changed : 0}
      />
      <TextField
        label="Place"
        bind:value={draft.location}
        maxlength={1000}
        autocomplete="off"
      />
      <TextField
        label="Notes"
        rows={4}
        bind:value={draft.notes}
        maxlength={20000}
      />
    </fieldset>
  {/if}
    {#if out}
      <p role="alert" class="failed" tabindex="-1">
        You are signed out, so nothing can be saved here. What you entered stays
        on this page. Copy what you need, then reload the page and sign in
        again.
      </p>
    {:else if refused !== undefined || failed}
      <p role="alert" class="failed" tabindex="-1">
        {#if refused}
          {refused}
        {:else if unconfirmed}
          Could not confirm the save. {opened
            ? "The change may already be in the calendar. Try again: it is made only once."
            : "The event may already be in the calendar. Try again: it is added only once."}
        {:else}
          Could not save. Check your connection and try again.
        {/if}
      </p>
    {/if}
    {#if opened?.has_reminder && !opened.event && !gone}
      <p class="audience">
        A phone or another app added a reminder. It stays as it is.
      </p>
    {/if}
  <div class="actions" bind:offsetHeight={bar}>
    {#if !gone && (!opened || opened.event)}
      <Button type="submit" variant="primary" loading={sending}>
        {unconfirmed && !sending ? "Try again" : "Save"}
      </Button>
    {/if}
    <Button
      disabled={sending}
      onclick={async () => {
        if (gone) done("gone");
        else if (await mayLeave()) done("closed");
      }}
    >
      {gone || (unconfirmed && !sending) || (opened && !opened.event)
        ? "Close"
        : "Cancel"}
    </Button>
    {#if opened && !gone}
      <span class="delete">
        <Button
          variant="quiet"
          disabled={locked}
          onclick={() => (deleting = true)}
        >
          {one ? "Delete this day" : "Delete event"}
        </Button>
      </span>
    {/if}
  </div>
</form>
{#if losing}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) losing = 0;
      }
    }
    title={losing === 1
      ? "Lose 1 changed day?"
      : `Lose ${String(losing)} changed days?`}
    description={(losing === 1 ? "This day was" : "These days were") +
      " changed, added or deleted one by one. The new start or repeat replaces that" +
      `${alsoFor(place)}.`}
  >
    {#snippet actions()}
      <Button onclick={() => (losing = 0)}>Keep editing</Button>
      <Button
        variant="danger"
        onclick={() => {
          losing = 0;
          void save(true);
        }}
      >
        Save anyway
      </Button>
    {/snippet}
  </Dialog>
{/if}
{#if leaving}
  {@const answer = leaving}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) answer(false);
      }
    }
    title="Discard what you entered?"
    description="It is not saved."
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          answer(false);
        }}
      >
        Keep editing
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          answer(true);
        }}
      >
        Discard
      </Button>
    {/snippet}
  </Dialog>
{/if}
{#if deleting && opened}
  <Delete
    {ctx}
    {opened}
    from={place}
    day={inFull(opened.day)}
    bind:busy={removing}
    done={(result: Outcome, denied?: ProblemError) =>
      confirmed("deleted", result, denied)}
  />
{/if}
{#if moving && opened}
  <Move
    {ctx}
    {opened}
    from={place}
    to={moving}
    bind:busy={removing}
    done={(result: Outcome, denied?: ProblemError, id?: string) =>
      confirmed("moved", result, denied, id)}
  />
{/if}

<style>
  form {
    display: grid;
    gap: var(--space-4);
    max-width: 34rem;
    margin-inline: auto;
  }
  h2,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    overflow-wrap: anywhere;
  }
  h2:focus {
    outline: none;
  }
  .about {
    display: grid;
    gap: var(--space-1);
  }
  .newer {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-sm);
    background: var(--warning-soft);
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--space-1) var(--space-3);
    margin: 0;
  }
  dt {
    font: var(--type-label);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  .delete {
    margin-inline-start: auto;
  }
  fieldset {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  .moment {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(9rem, 100%), 1fr));
    align-items: start;
    gap: var(--space-3);
  }
  .zone {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
  .zone,
  .scope,
  .audience {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .calendar {
    display: grid;
    gap: var(--space-3);
  }
  .failed {
    color: var(--danger);
  }
  .move,
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .actions {
    padding-top: var(--space-4);
    border-top: 1px solid var(--line);
  }
  @container calendar (inline-size < 560px) {
    .pinned {
      padding-bottom: var(--covered);
    }
    /* The page has a padding, which the line covers too. */
    .pinned .actions {
      position: sticky;
      bottom: calc(var(--covered) - var(--space-4));
      z-index: 1;
      margin: 0 calc(-1 * var(--space-4)) calc(-1 * var(--space-4));
      padding: var(--space-3) var(--space-4);
      background: var(--surface);
    }
    /* What has the focus is above the line. */
    .pinned > :global(:not(.actions)),
    .pinned > :global(:not(.actions) *) {
      scroll-margin-block-end: calc(
        var(--bar) + var(--covered) + var(--space-2)
      );
    }
  }
</style>
