<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    Icon,
    IconButton,
    itemMenu,
    listMembers,
    sharesWithMe,
    MenuButton,
    ProblemView,
    provideUiTexts,
    RadioGroup,
    Spinner,
    type MenuItem,
    type Point,
    type UiTexts,
  } from "@stube/ui";
  import {
    asked,
    calendars,
    canChange,
    FORM,
    SUBSCRIBE,
    linked,
    lost,
    read,
    signedOut,
    withPeople,
    type Calendar,
    type Days,
    type Link,
    type Opened,
    type Outcome,
    type RecentOutcome,
  } from "./api.ts";
  import {
    clientOf,
    local,
    newKey,
    retryAfter,
    type Schemas,
  } from "./client.ts";
  import Day from "./Day.svelte";
  import DeleteCalendar from "./DeleteCalendar.svelte";
  import Deleted from "./Deleted.svelte";
  import Details from "./Details.svelte";
  import EventForm from "./EventForm.svelte";
  import { follow, snapshotOf, type Snapshot } from "./follow.ts";
  import { Hiding } from "./hiding.ts";
  import Hours from "./Hours.svelte";
  import Import from "./Import.svelte";
  import type { Result } from "./form.ts";
  import {
    continues,
    ITEMS,
    keyOf,
    keysOf,
    type CalendarSteps,
  } from "./item-actions.ts";
  import ItemMenus from "./ItemMenus.svelte";
  import Month from "./Month.svelte";
  import {
    addDays,
    addMonths,
    byDay,
    dateFormat,
    lastDay,
    rangeFormat,
    shortRange,
    today as todayIn,
    week,
    weekday,
    weekend,
    weeks,
    weekStart,
    type Occurrence,
  } from "./month.ts";
  import Calendars from "./Calendars.svelte";
  import LeaveCalendar from "./LeaveCalendar.svelte";
  import Naming from "./Naming.svelte";
  import NewAddress from "./NewAddress.svelte";
  import Recent from "./Recent.svelte";
  import { save } from "./save.ts";
  import ShareCalendar from "./ShareCalendar.svelte";
  import Subscribe from "./Subscribe.svelte";
  import type { SubscribeOutcome } from "./subscribe.ts";
  import TakeOver from "./TakeOver.svelte";
  import { texts } from "./texts/index.ts";
  import { lastView, keepView, views, type View } from "./view.ts";

  type Held = { message: string; refresh?: true } | { problem: ProblemError };

  let {
    ctx,
    uiTexts,
  }: {
    ctx: ModuleContext;
    /** The texts of the shared components, unless they are in English. */
    uiTexts?: UiTexts | undefined;
  } = $props();

  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });

  const t = texts();

  const deviceZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
  const locale = $derived(ctx.session.locale);
  const firstDay = $derived(weekStart(locale));
  let zone = $state(deviceZone());
  /** The times follow the device. When it has moved since, the page says so. */
  const zoneAtFirst = deviceZone();
  let today = $state(todayIn(deviceZone()));
  let selected = $state(todayIn(deviceZone()));
  // svelte-ignore state_referenced_locally
  let view = $state<View>(lastView(ctx.session) ?? "week");
  let root = $state<HTMLElement>();
  let width = $state(0);
  /** No room for a line of buttons. Its scrollbar does not count, or it could flicker. */
  const narrow = $derived(width > 0 && width < 560);
  /** How large the text is beside its usual size. A new width measures it again. */
  const scale = $derived(
    width > 0 && root ? parseFloat(getComputedStyle(root).fontSize) / 15 : 1,
  );
  /** Room for the calendars at the side. Else they are behind a button. */
  const wide = $derived(width >= 860 * Math.max(1, scale));
  /** Large text on a small phone: the date needs a line of its own. */
  const tight = $derived(narrow && width < 240 * scale);
  let stepsLine = $state<HTMLElement>();
  let newWords = $state<HTMLElement>();
  /** The words of a new event do not fit beside the steps of a narrow window. */
  let short = $state(false);
  $effect(() => {
    const line = stepsLine;
    const text = newWords;
    const button = text?.closest("button");
    // Each width of the window measures again. The line itself changes its height with the words.
    if (!width || !narrow || !line || !text || !button) {
      short = false;
      return;
    }
    const own = (style: CSSStyleDeclaration, ...names: string[]) =>
      names.reduce((sum, n) => sum + parseFloat(style.getPropertyValue(n)), 0);
    const measure = () => {
      let needed =
        text.offsetWidth +
        own(
          getComputedStyle(button),
          "padding-left",
          "padding-right",
          "border-left-width",
          "border-right-width",
        );
      const gap = own(getComputedStyle(line), "column-gap");
      for (const item of line.children)
        if (!item.contains(button))
          needed += item.getBoundingClientRect().width + gap;
      short = Math.ceil(needed) > line.clientWidth;
    };
    measure();
    // A font that comes late, or other words.
    const resized = new ResizeObserver(measure);
    for (const item of [text, ...line.children])
      if (!item.contains(button)) resized.observe(item);
    return () => {
      resized.disconnect();
    };
  });
  /**
   * The view on screen. A narrow window has no room for a work week and shows the week; what
   * they chose is kept for a wide one.
   */
  const shown = $derived<View>(narrow && view === "work" ? "week" : view);
  /** A week on a phone is a strip of its days, with the chosen one as a list. */
  const strip = $derived(narrow && shown === "week");
  /** The days that are shown. */
  const days = $derived(
    shown === "day"
      ? [selected]
      : shown === "month"
        ? weeks(selected, firstDay).flat()
        : week(selected, firstDay).filter(
            (day) =>
              shown === "week" || !weekend(locale).includes(weekday(day)),
          ),
  );
  const name = $derived(
    shown === "day"
      ? dateFormat(locale, { dateStyle: "full" })(selected)
      : shown === "month"
        ? dateFormat(locale, { month: "long", year: "numeric" })(selected)
        : rangeFormat(locale)(days[0] ?? selected, days.at(-1) ?? selected),
  );
  /** The same for the one line that a narrow window has for it. */
  const shortName = $derived(
    shown === "month"
      ? dateFormat(locale, { month: "short", year: "numeric" })(selected)
      : shortRange(locale, today)(days[0] ?? selected, days.at(-1) ?? selected),
  );

  const fullDay = $derived(dateFormat(locale, { dateStyle: "full" }));

  /** The calendars that this person can use. */
  let listed = $state.raw<Calendar[]>();
  /** The people of the household, once a calendar is about more than this person. */
  let names = $state.raw<ReadonlyMap<string, string>>(new Map());
  /** The shares that name this person, by calendar. */
  let shares = $state.raw<ReadonlyMap<string, string>>(new Map());
  const places = $derived(listed?.map((one) => withPeople(one, names, shares)));
  const writable = $derived(places?.some(canChange));
  /** A guest has no part in the household, and adds no calendar. */
  const member = $derived(places?.some(({ kind }) => kind === "shared"));
  // svelte-ignore state_referenced_locally
  const hiding = new Hiding(ctx);
  /** The IDs of those that they do not want to see. */
  const hidden = $derived(
    (places ?? []).filter((place) => hiding.hides(place)).map(({ id }) => id),
  );
  /** What the server found, and the days in view. */
  let found = $state.raw<{ items: Occurrence[]; from: string; to: string }>();
  const events = $derived.by(() => {
    if (!found) return undefined;
    const shown = found.items.filter((item) => !hidden.includes(item.calendar));
    return byDay(shown, found.from, found.to);
  });
  /** The first and last day that `events` is about. */
  let loaded = $state<string>();
  const range = $derived(`${days[0] ?? ""} ${days.at(-1) ?? ""}`);
  let incomplete = $state(false);
  let problem = $state.raw<ProblemError>();
  /** A guest with one calendar has nothing to choose. */
  const beside = $derived(wide && !problem && places?.length !== 1);
  /** An event that is shown to read. */
  interface Seen {
    row: Occurrence;
    days: Days;
    /** One day of a repeating event was chosen: a change can be about more days. */
    asks: boolean;
    opened: Opened;
    /** The whole event behind that day. */
    series: Opened | undefined;
    /** It was just saved, maybe to a place that is not in view behind this. */
    saved?: boolean;
  }
  /**
   * An event is open to read, or the form for a new event or for `opened`, or the import of a
   * file. After the form of an event that was read, it is there to read again.
   */
  let form = $state.raw<{
    seen?: Seen;
    opened?: Opened;
    /** When a new event starts, if they pointed at a time. */
    start?: string | undefined;
    importing?: boolean;
  }>();
  /** The calendar of the open event. */
  const openIn = $derived(
    places?.find(
      ({ id }) => id === (form?.opened ?? form?.seen?.opened)?.calendar,
    ),
  );
  /** The open event, unless it is in the form. Who can only see it gets no form. */
  const reading = $derived(
    form?.opened && openIn && !canChange(openIn)
      ? form.opened
      : !form?.opened && form?.seen?.opened,
  );
  /** A route with its query, without a trailing question mark. */
  const routeOf = (path: string, query: URLSearchParams) =>
    path + (query.size ? "?" + query.toString() : "");
  /** The real page behind a form or the subscribe form. Never one of those. */
  function rememberHome(path = ctx.route.path, query = ctx.route.query) {
    if (path === FORM || path === SUBSCRIBE) return;
    home = routeOf(path, query);
  }
  /** Asked again after a wait, in which it may have opened. */
  const isOpen = () =>
    form !== undefined || (subscribing && listed !== undefined);
  /** A repeating event that they want to change: one day of it, or all? */
  let choosing = $state.raw<Seen>();
  /** The day whose events are listed, when not all fit on its hours. */
  let listing = $state<string>();
  /** A calendar gets a name: a new one, or this one. */
  let naming = $state.raw<{ calendar?: Calendar; own?: boolean }>();
  /** A subscribed calendar gets a new address. */
  let addressing = $state.raw<Calendar>();
  /** The calendar that they are asked about before it is deleted. */
  let deleting = $state.raw<Calendar>();
  /** The calendar that they are asked about before they leave it. */
  let quitting = $state.raw<Calendar>();
  /** The calendar without an owner that this person is asked about. */
  let taking = $state.raw<Calendar>();
  /** The calendar whose people are open. */
  let sharing = $state.raw<Calendar>();
  /** The list of deleted calendars is open. */
  let restoring = $state(false);
  /** The calendar whose deleted events are shown. */
  let recent = $state.raw<Calendar>();
  let opening = $state(false);
  /** A background load found that the sign-in ended while the form is open. */
  let out = $state(false);
  /** The route behind the form. */
  let home = "/";
  /** The form to subscribe to a published calendar is open at its own route. */
  let subscribing = $state(false);
  /** Which open subscribe form this is, so an old answer cannot close a newer one. */
  let subscribeToken = $state(0);
  /** A subscribe link arrived while a form or dialog was in the way. */
  let pendingSubscribe = $state(false);
  /** Messages from a subscribe form that already closed, until the page can show them. */
  let held = $state.raw<Held[]>([]);
  let holding = $state(false);
  /** Counts local changes of the calendar list, so that an older read cannot undo one. */
  let listVersion = 0;
  let notice = $state<string>();
  /** The calendar whose requested read is followed. */
  let watching = $state.raw<readonly string[]>([]);
  /** The requested reads that are followed, by calendar ID. */
  const follows = new SvelteMap<string, { stop: () => void }>();
  /** An event that a link names, until its day is known. */
  let link = $state.raw<Link>();
  /** The key of the event that the link led to. */
  let chosen = $state<string>();
  let generation = 0;
  /** Counts reads of the days, so that a late answer does not undo a newer one. */
  let reads = 0;
  /** The sign-in ended behind an open dialog. */
  let stale = $state(false);

  function syncWatching() {
    watching = [...follows.keys()];
  }

  function stopFollowing(id: string) {
    follows.get(id)?.stop();
    follows.delete(id);
    syncWatching();
  }

  function stopWatching() {
    for (const current of follows.values()) current.stop();
    follows.clear();
    syncWatching();
  }

  const dialogOpen = () =>
    Boolean(
      (naming ??
        addressing ??
        deleting ??
        sharing ??
        quitting ??
        taking ??
        restoring) ||
      recent,
    );
  /** Nothing typed or open hides the calendar page and its one alert. */
  const calendarPage = () =>
    !form && !subscribing && !dialogOpen() && !listing && !choosing;

  /** Holds a message until no form or dialog is in front of the calendar page. */
  function tell(message: string, refresh = false) {
    const item: Held = refresh ? { message, refresh: true } : { message };
    if (calendarPage() && !held.length && !holding && !refresh) {
      notice = message;
      return;
    }
    held = [...held, item];
  }

  // A held message waits until the calendar page is visible again.
  $effect(() => {
    if (!calendarPage() || problem || !held.length || holding) return;
    const next = held[0];
    if (!next) return;
    if ("problem" in next) {
      held = held.slice(1);
      untrack(() => {
        clear();
        refuse(next.problem);
      });
      return;
    }
    if (next.refresh) {
      holding = true;
      held = held.slice(1);
      untrack(() => {
        void refresh().then(() => {
          holding = false;
          if (calendarPage() && !problem) notice = next.message;
          else held = [next, ...held];
        });
      });
      return;
    }
    held = held.slice(1);
    notice = next.message;
  });

  // A subscribe link waits while a dialog or a typed form is in the way.
  $effect(() => {
    if (!pendingSubscribe || !calendarPage()) return;
    untrack(openSubscribe);
  });

  // The dialog is closed: the page asks again, and says what it finds.
  $effect(() => {
    if (!stale || form || subscribing || dialogOpen()) return;
    stale = false;
    untrack(() => void refresh());
  });

  /** A background refusal leaves typed words and open dialogs alone. */
  function signedOutWhileBusy(denied?: ProblemError) {
    stopWatching();
    const signed = !denied || signedOut(denied);
    if (form || subscribing) {
      if (signed) out = true;
      else stale = true;
      return;
    }
    if (dialogOpen()) {
      notice = undefined;
      stale = true;
      return;
    }
    clear();
    if (denied) refuse(denied);
  }

  /** Everything that a person without access must not see any more. */
  function clear() {
    generation++;
    stale = false;
    stopWatching();
    if (form) void leaveForm();
    listed = undefined;
    names = new Map();
    shares = new Map();
    hiding.clear();
    found = undefined;
    loaded = undefined;
    incomplete = false;
    form = undefined;
    choosing = undefined;
    listing = undefined;
    naming = undefined;
    addressing = undefined;
    deleting = undefined;
    sharing = undefined;
    quitting = undefined;
    taking = undefined;
    restoring = false;
    recent = undefined;
    opening = false;
    notice = undefined;
    link = undefined;
    chosen = undefined;
    pendingSubscribe = false;
  }

  /** Without what they hide, so that it does not use up the answer. A link looks at `all`. */
  async function load(from: string, to: string, all = hiding.needsAll) {
    const items: Occurrence[] = [];
    let missing = false;
    let cursor = null as string | null;
    // More than this is not readable anyway, also in six weeks.
    for (let page = 0; page < 20; page++) {
      const query = {
        from,
        to,
        time_zone: zone,
        limit: 200,
        ...(all ? {} : { shown: true }),
        ...(cursor ? { cursor } : {}),
      };
      const { data } = await clientOf(ctx).GET("/api/calendar/v1/occurrences", {
        params: { query },
      });
      const answer: Schemas["CalendarOccurrences"] = data;
      items.push(...answer.items);
      missing ||= answer.incomplete;
      cursor = answer.next_cursor;
      if (!cursor) break;
    }
    return {
      found: { items, from, to },
      missing: missing || cursor !== null,
    };
  }

  /**
   * The day in this time zone on which a linked event is. The link has the day by the clocks of
   * the event, which can be one day off.
   */
  async function locate({ id, day }: Link) {
    if (day) {
      const near = await load(addDays(day, -1), addDays(day, 2), true);
      const rows = near.found.items.filter((item) => item.id === id);
      const on = (row: Occurrence) => {
        const first = row.start.slice(0, 10);
        const last = lastDay(row);
        return day < first ? first : day > last ? last : day;
      };
      const row = rows.find((row) => on(row) === day) ?? rows[0];
      if (row) return { row, day: on(row) };
    }
    try {
      const { data } = await clientOf(ctx).GET("/api/calendar/v1/events/{id}", {
        params: { path: { id: local(id) } },
      });
      const { event } = data;
      const start = event?.start.date ?? event?.start.date_time?.slice(0, 10);
      if (!day && start) return await locate({ id, day: start });
      return { day, notice: t.notices.linkedDayGone };
    } catch (error) {
      if (!(error instanceof ProblemError && error.status === 404)) throw error;
      return { day, notice: t.notices.linkedGone };
    }
  }

  /**
   * The day of a link, in the view that they used last. A work week leaves out the weekend, so
   * a link there shows the whole week. It is not kept, as they did not choose it.
   */
  function visit(day: string) {
    const last = lastView(ctx.session) ?? view;
    const left = last === "work" && weekend(locale).includes(weekday(day));
    view = left ? "week" : last;
    selected = day;
  }

  /** Marks the event of a link and brings it into view. */
  async function mark(row: Occurrence) {
    chosen = keyOf(row);
    await tick();
    // Not there when it is one of those behind "+3".
    const target = root?.querySelector<HTMLElement>(
      '[data-event][aria-current="true"]',
    );
    target?.focus({ preventScroll: intoView(target) });
  }

  /** In the hours the middle, or the start of an event that is longer than what fits. */
  function intoView(target: HTMLElement) {
    const hours = target.closest("[data-hours]") && target.closest(".hours");
    if (!hours) return false;
    const long = target.offsetHeight > hours.clientHeight / 2;
    target.scrollIntoView({ block: long ? "start" : "center" });
    return true;
  }

  /** Brings what was just saved into view, or the button that counts it. The focus stays. */
  function reveal(id: string, recurrence: string | null | undefined) {
    const rows = [`[data-hours="${selected}"] `, "[data-hours] "].flatMap(
      (day) => [
        ...(root?.querySelectorAll<HTMLElement>(
          `${day}[data-event], ${day}[data-held]`,
        ) ?? []),
      ],
    );
    const row =
      rows.find((row) => keysOf(row).includes(`${id} ${recurrence ?? ""}`)) ??
      rows.find((row) => keysOf(row).some((key) => key.startsWith(id + " ")));
    if (row) intoView(row);
  }

  /** The link stands for the day no longer, so the address does not say it. */
  function unlink() {
    link = undefined;
    chosen = undefined;
    if (linked(ctx.route)) ctx.navigate("/", { replace: true });
  }

  /** Without names the page says that there are other people, and how many. */
  async function learnNames() {
    const { accountId } = ctx.session;
    const ids = (listed ?? []).flatMap(({ owner, people }) =>
      [owner, ...(people ?? [])].filter((id) => id != null),
    );
    if (ids.every((id) => id === accountId || names.has(id))) return;
    try {
      const all = await listMembers(ctx.api, ctx.signal);
      if (isListed())
        names = new Map(all.map(({ id, display_name }) => [id, display_name]));
    } catch {
      // The next refresh asks again.
    }
  }

  /** Asked again after a wait, in which the page may have been cleared. */
  const isListed = () => listed !== undefined;
  /** Until the answer, leaving a calendar is not offered. */
  async function learnShares() {
    if (!listed?.some(({ kind, mine }) => kind === "added" && !mine)) return;
    try {
      const all = await sharesWithMe(ctx.api, ctx.signal);
      // Not after the page was cleared.
      if (!isListed()) return;
      const mine = all.filter(
        ({ subject }) => subject === ctx.session.accountId,
      );
      shares = new Map(mine.map(({ id, object }) => [object.id, id]));
    } catch {
      // The next refresh asks again.
    }
  }

  /** The range that was last asked for. */
  let askedRange = "";
  // A kept work week covers other days as soon as the window is narrow, or wide again.
  $effect(() => {
    // Only the weeks have a work week to widen or narrow.
    if (shown === "day" || shown === "month") return;
    untrack(() => {
      if (view === "work" && askedRange && askedRange !== range) void refresh();
    });
  });

  /** Loads the days in view. What was loaded before stays until the answer. */
  async function refresh() {
    // What a person has typed is not thrown away by a refresh.
    const asking = dialogOpen();
    if (form || asking || ctx.signal.aborted) return;
    const now = deviceZone();
    if (now !== zone) {
      zone = now;
      loaded = undefined;
    }
    today = todayIn(zone);
    const current = ++generation;
    reads++;
    const listAt = listVersion;
    problem = undefined;
    notice = undefined;
    const followed = link;
    try {
      const target = followed && (await locate(followed));
      if (current !== generation) return;
      if (target) visit(target.day ?? selected);
      // The link does not change what they hide.
      if (target?.row) hiding.showHere(target.row.calendar);
      const wanted = range;
      askedRange = wanted;
      const known = hiding.known();
      const from = days[0] ?? selected;
      if (wanted !== loaded) found = undefined;
      const [mine, answer] = await Promise.all([
        calendars(ctx),
        load(from, addDays(days.at(-1) ?? from, 1)),
      ]);
      if (current !== generation) return;
      if (listAt === listVersion) {
        listed = mine;
        hiding.settle(mine, known);
        void learnNames();
        void learnShares();
      }
      found = answer.found;
      loaded = wanted;
      incomplete = answer.missing;
      if (!target) return;
      link = undefined;
      notice = target.notice;
      if (!target.row) return;
      await mark(target.row);
      await pick(target.row);
    } catch (error) {
      if (current !== generation) return;
      const status = error instanceof ProblemError ? error.status : 0;
      // What was typed outlives a lost connection. The days load again afterwards.
      if (isOpen() && (signedOut(error) || ![403, 404].includes(status))) {
        out = signedOut(error);
        return;
      }
      clear();
      // Refresh tries the link again.
      link = followed;
      problem =
        error instanceof ProblemError
          ? error
          : new ProblemError(
              { title: t.page.loadFailed },
              new Response(null, { status: 503 }),
            );
    }
  }
  /** Reloads the days after a read stored something, also while a panel is open. */
  async function reloadEvents(): Promise<boolean> {
    const aborted = () => ctx.signal.aborted;
    if (aborted()) return false;
    const wanted = range;
    const read = ++reads;
    const from = days[0] ?? selected;
    try {
      const answer = await load(from, addDays(days.at(-1) ?? from, 1));
      if (aborted() || !isListed()) return false;
      if (wanted !== range || read !== reads) return true;
      found = answer.found;
      loaded = wanted;
      incomplete = answer.missing;
      return true;
    } catch (error) {
      if (aborted() || !isListed()) return false;
      if (wanted !== range) return true;
      const denied = error instanceof ProblemError ? error : undefined;
      if (signedOut(error) || denied?.status === 401) {
        signedOutWhileBusy(denied);
        return false;
      }
      if (denied && [403, 404].includes(denied.status)) {
        clear();
        refuse(denied);
        return false;
      }
      notice = t.subscription.followFailed;
      return false;
    }
  }

  /** Settings owns app passwords, so this window never handles one. */
  function connectPhone() {
    ctx
      .openModule("system:settings", "/app-passwords?connect=calendar")
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        ctx.toast(t.page.connectElsewhere, { kind: "error" });
      });
  }

  async function named(saved?: Calendar, denied?: ProblemError) {
    const { calendar } = naming ?? {};
    naming = undefined;
    if (denied && !(calendar && denied.status === 404)) {
      clear();
      refuse(denied);
      return;
    }
    if (!saved && !denied) return;
    await refresh();
    if (problem) return;
    if (saved)
      ctx.toast(calendar ? t.done.calendarChanged : t.done.calendarAdded);
    else if (calendar) notice = t.notices.calendarGone(calendar.name);
  }

  async function deleted(result: Outcome, denied?: ProblemError) {
    const place = deleting;
    deleting = undefined;
    if (denied) {
      clear();
      refuse(denied);
    } else if (result === "done") {
      if (place) stopFollowing(place.id);
      await refresh();
      if (!problem) ctx.toast(t.done.calendarDeleted);
    }
  }

  async function left(result: Outcome, denied?: ProblemError) {
    quitting = undefined;
    if (denied) {
      clear();
      refuse(denied);
    } else if (result === "done") {
      await refresh();
      if (!problem) ctx.toast(t.done.calendarLeft);
    }
  }

  async function taken(result: Outcome, denied?: ProblemError) {
    const { name = "" } = taking ?? {};
    taking = undefined;
    // Also when it was not done: whoever was faster shows in the list.
    await refresh();
    if (problem) return;
    if (result === "done") ctx.toast(t.done.calendarTaken);
    else if (denied)
      notice =
        denied.status === 404
          ? t.notices.calendarGone(name)
          : t.notices.cannotTakeOver(name);
  }

  async function restored(calendar?: Calendar, denied?: ProblemError) {
    restoring = false;
    if (denied) {
      clear();
      refuse(denied);
    } else if (calendar) {
      void hiding.reveal(calendar);
      await refresh();
      if (!problem) ctx.toast(t.done.calendarRestored);
    }
  }

  async function recentDone(outcome: RecentOutcome) {
    const place = recent;
    recent = undefined;
    if (!place) return;
    if (outcome.result === "restored") {
      await hiding.reveal(place);
      await refresh();
      if (!problem) ctx.toast(t.done.eventRestored);
    } else if (outcome.result === "gone") {
      await refresh();
      if (!problem) notice = t.notices.calendarGone(place.name);
    } else if (outcome.result === "denied") {
      clear();
      refuse(outcome.problem);
    }
  }

  /** Follows a requested read by asking the list again, for 30 seconds at most. */
  function followFeed(
    place: Calendar,
    sent: Calendar,
    kind: "refresh" | "address" | "subscribe",
  ) {
    stopFollowing(place.id);
    const before: Snapshot = snapshotOf(sent.subscription) ??
      snapshotOf(place.subscription) ?? {
        state: "",
        refreshed_at: null,
        problem: null,
        skipped: null,
        private: null,
      };
    /** An earlier read stored events that this page has not loaded. */
    const unseen =
      sent.subscription?.refreshed_at !== place.subscription?.refreshed_at;
    const id = place.id;
    const current = follow({
      id,
      before,
      read: async () => {
        const asked = generation;
        const listAt = listVersion;
        const items = await calendars(ctx);
        // The person may have changed the list since.
        if (listAt !== listVersion) return listed ?? items;
        return asked === generation ? items : (listed ?? items);
      },
      update: (items) => {
        if (!ctx.signal.aborted) listed = items;
      },
      done: async (now, result) => {
        stopFollowing(id);
        const name = now?.name ?? place.name;
        if (result === "gone") {
          const asked = generation;
          await reloadEvents();
          if (!problem && asked === generation)
            notice = t.notices.calendarGone(name);
          return;
        }
        if (result === "unreachable") {
          notice = t.subscription.followFailed;
          return;
        }
        if (result === "updated" || unseen) {
          const loaded = await reloadEvents();
          if (!loaded || problem || follows.has(id)) return;
          if (result === "checked") result = "updated";
        }
        notice = {
          updated: t.subscription.announce.updated(name),
          failed: t.subscription.announce.failed(name),
          waiting: t.subscription.announce.waiting(name),
          checked: t.subscription.announce.checked(name),
        }[result];
      },
      fail: (error) => {
        stopFollowing(id);
        if (ctx.signal.aborted) return;
        const denied = error instanceof ProblemError ? error : undefined;
        if (signedOut(error) || denied?.status === 401) {
          signedOutWhileBusy(denied);
        } else if (denied && [403, 404].includes(denied.status)) {
          clear();
          refuse(denied);
        } else {
          notice = t.subscription.followFailed;
        }
      },
    });
    follows.set(id, current);
    syncWatching();
    notice =
      kind === "address"
        ? t.subscription.announce.address(place.name)
        : t.subscription.announce.reading(place.name);
  }

  async function refreshFeed(place: Calendar) {
    notice = undefined;
    try {
      const { data } = await clientOf(ctx).POST(
        "/api/calendar/v1/calendars/{id}/refresh",
        {
          params: { path: { id: local(place.id) }, header: newKey() },
        },
      );
      followFeed(place, data, "refresh");
    } catch (error) {
      if (ctx.signal.aborted) return;
      const denied = error instanceof ProblemError ? error : undefined;
      if (signedOut(error) || denied?.status === 401) {
        signedOutWhileBusy(denied);
      } else if (denied && [403].includes(denied.status)) {
        clear();
        refuse(denied);
      } else if (denied?.status === 404) {
        await refresh();
        if (!problem) notice = t.notices.calendarGone(place.name);
      } else if (denied?.status === 429) {
        const wait = retryAfter(denied);
        notice =
          wait !== undefined
            ? t.subscription.rateLimited(wait)
            : (denied.detail ?? denied.title);
      } else if (denied?.status === 400) {
        notice = denied.errors[0]?.detail ?? denied.detail ?? denied.title;
      } else {
        notice = t.subscription.refreshFailed;
      }
    }
  }

  async function addressed(saved?: Calendar, denied?: ProblemError) {
    const calendar = addressing;
    addressing = undefined;
    if (denied) {
      if (calendar && denied.status === 404) {
        await refresh();
        if (!problem) notice = t.notices.calendarGone(calendar.name);
        return;
      }
      clear();
      refuse(denied);
      return;
    }
    if (!saved || !calendar) return;
    followFeed(calendar, saved, "address");
  }

  /** Closes the subscribe form from every way out: Back, Cancel, success and denials. */
  async function closeSubscribe(
    navigate = false,
    denied?: ProblemError,
    refreshPage = true,
  ) {
    if (!subscribing) return;
    if (refreshPage) holding = true;
    subscribing = false;
    try {
      if (navigate && (ctx.route.path === SUBSCRIBE || ctx.route.path === FORM))
        ctx.navigate(home, { replace: true });
      await tick();
      if (denied) {
        clear();
        refuse(denied);
        return;
      }
      focusSubscribe();
      if (!refreshPage) return;
      await refresh();
      await tick();
      // The button may be another one now. A person who moved on is left alone.
      const place = root?.getRootNode() as Document | ShadowRoot | undefined;
      if (
        !problem &&
        calendarPage() &&
        !root?.contains(place?.activeElement ?? null)
      )
        focusSubscribe();
    } finally {
      if (refreshPage) holding = false;
    }
  }

  function subscribeMessage(outcome: SubscribeOutcome): string | undefined {
    const all = texts().subscription;
    const s = all.subscribe;
    switch (outcome.kind) {
      case "invalid":
        if (outcome.pointer === "/name")
          return `${s.notAdded} ${s.nameInvalid}`;
        if (outcome.pointer === "/address")
          return `${s.notAdded} ${all.newAddress.invalid}`;
        return s.refusedLeft;
      case "limited": {
        const reason =
          outcome.wait !== undefined
            ? all.rateLimited(outcome.wait)
            : (outcome.problem.detail ?? outcome.problem.title);
        return `${outcome.uncertain ? s.unknownLeft : s.notAdded} ${reason}`;
      }
      case "full":
        return `${s.notAdded} ${s.full}`;
      case "refused":
        return s.refusedLeft;
      case "signedOut":
        return s.signedOut;
      case "lost":
        return s.unknownLeft;
      case "tooOld":
        return s.tooOld;
      default:
        return undefined;
    }
  }

  async function subscribeOutcome(outcome: SubscribeOutcome, token: number) {
    const active = subscribing && token === subscribeToken;
    if (outcome.kind === "closed") {
      if (active) await closeSubscribe(true);
      return;
    }
    if (outcome.kind === "saved") {
      const saved = outcome.calendar;
      if (listed && !listed.some(({ id }) => id === saved.id)) {
        listed = [...listed, saved];
        listVersion++;
      }
      // The days are missing when their load failed behind the form.
      if (active) await closeSubscribe(true, undefined, !found);
      followFeed(saved, saved, "subscribe");
      return;
    }
    if (outcome.kind === "denied") {
      if (active) await closeSubscribe(true, outcome.problem);
      else held = [...held, { problem: outcome.problem }];
      return;
    }
    const message = subscribeMessage(outcome);
    if (active || !message) return;
    tell(
      message,
      outcome.kind === "lost" ||
        (outcome.kind === "limited" && outcome.uncertain),
    );
  }

  /** Where focus goes when the form closes: Subscribe beside a wide calendar, else Calendars. */
  function focusSubscribe() {
    const target =
      root?.querySelector<HTMLElement>("[data-subscribe]") ??
      root?.querySelector<HTMLElement>("[data-calendars]");
    target?.focus();
  }

  async function hide(place: Calendar, away: boolean) {
    const kept = hiding.keep(place, away);
    // Its events are not here yet.
    if (!away && place.hidden !== undefined) void refresh();
    const error = await kept;
    if (ctx.signal.aborted) return;
    if (!error) {
      // Without them the rest may fit into the answer.
      if (away && incomplete) await refresh();
      return;
    }
    const denied = error instanceof ProblemError ? error : undefined;
    if (denied && [401, 403].includes(denied.status)) {
      clear();
      refuse(denied);
    } else if (denied?.status === 404) {
      await refresh();
      if (!problem) notice = t.notices.calendarGone(place.name);
    } else
      notice = away
        ? t.notices.hideFailed(place.name)
        : t.notices.showFailed(place.name);
  }

  let saving = $state(false);
  const steps: CalendarSteps = $derived({
    saving,
    watching,
    share: (calendar: Calendar) => (sharing = calendar),
    hide: (calendar: Calendar) => void hide(calendar, true),
    leave: (calendar: Calendar) => (quitting = calendar),
    takeOver: (calendar: Calendar) => (taking = calendar),
    rename: (calendar: Calendar) => (naming = { calendar }),
    recolour: (calendar: Calendar) => (naming = { calendar, own: true }),
    recent: (calendar: Calendar) => (recent = calendar),
    save: (calendar: Calendar) => void saveFile(calendar),
    remove: (calendar: Calendar) => (deleting = calendar),
    refresh: (calendar: Calendar) => void refreshFeed(calendar),
    address: (calendar: Calendar) => (addressing = calendar),
  });
  /** What asks something, or says something on the page, comes after the panel. */
  const panelSteps: CalendarSteps = $derived.by(() => {
    const after =
      (step: (calendar: Calendar) => void) => (calendar: Calendar) =>
        void closePanel().then(() => {
          step(calendar);
        });
    return {
      saving,
      watching,
      hide: steps.hide,
      share: after(steps.share),
      leave: after(steps.leave),
      takeOver: after(steps.takeOver),
      rename: after(steps.rename),
      recolour: after(steps.recolour),
      recent: after(steps.recent),
      save: after(steps.save),
      remove: after(steps.remove),
      refresh: steps.refresh,
      address: after(steps.address),
    };
  });
  async function saveFile(place: Calendar) {
    saving = true;
    await save(ctx, place);
    saving = false;
  }

  function choose(day: string) {
    const before = range;
    selected = day;
    unlink();
    if (range !== before) void refresh();
  }

  function show(as: View) {
    const before = range;
    view = as;
    keepView(ctx.session, as);
    if (range !== before) void refresh();
  }

  let hours = $state<{ showNow: () => void }>();
  async function toToday() {
    today = todayIn(zone);
    choose(today);
    await tick();
    hours?.showNow();
  }

  const unit = $derived(shown === "work" ? "week" : shown);
  const step = (by: 1 | -1) =>
    shown === "month"
      ? addMonths(selected, by)
      : addDays(selected, shown === "day" ? by : 7 * by);

  /** Shows a day of a week alone. Its button is gone then. */
  async function enter(day: string) {
    if (day !== selected) unlink();
    selected = day;
    show("day");
    await tick();
    root?.querySelector<HTMLElement>('[role="region"]')?.focus();
  }

  /** A day on a phone has its events as a list below the hours, as the week and month have. */
  const below = $derived(narrow && shown === "day");
  /** Leads from what the hours do not draw to the list below them. */
  async function point() {
    unlink();
    await tick();
    const row = root?.querySelector<HTMLElement>("[data-list] [data-event]");
    row?.focus({ preventScroll: true });
    row?.closest("li")?.scrollIntoView({ block: "nearest" });
  }

  /** The contact is where a birthday changes. The calendar stays as it is behind it. */
  function openContact({ id, title }: Occurrence) {
    notice = undefined;
    ctx.openModule("contacts", `/contact/${id}`).catch((error: unknown) => {
      // The host already told the person about its window limit.
      if ((error as Error).name === "QuotaExceededError") return;
      listing = undefined;
      notice = t.notices.contactFailed(title);
    });
  }

  const pick = (row: Occurrence) =>
    open(row, row.too_often ? "all" : "one", true);

  async function open(row: Occurrence, days: Days, chosen = false) {
    if (row.birthday) {
      openContact(row);
      return;
    }
    listing = undefined;
    const seen = await see(row, days, chosen);
    if (!seen || subscribing || ctx.route.path === SUBSCRIBE) return;
    const { opened } = seen;
    const place = places?.find(({ id }) => id === opened.calendar);
    // Nothing to read, but it can be deleted.
    if (!opened.event && place && canChange(place)) openForm({ opened });
    else openForm({ seen });
  }

  /** Reads an event, and how it repeats when this is one day of it. */
  async function see(
    row: Occurrence,
    days: Days,
    chosen: boolean,
  ): Promise<Seen | undefined> {
    // Too many days to name one, or only one there is.
    const part =
      row.repeats &&
      !row.too_often &&
      row.recurrence_id !== null &&
      days === "one";
    const [opened, series] = await Promise.all([
      look(row, days),
      part
        ? read(ctx, asked(row, "all")).catch(() => undefined)
        : Promise.resolve(undefined),
    ]);
    return opened && { row, days, asks: part && chosen, opened, series };
  }

  /** The form of the event that they read. */
  async function edit(seen: Seen, days = seen.days) {
    choosing = undefined;
    const opened =
      days === seen.days
        ? seen.opened
        : days === "all" && seen.series
          ? seen.series
          : await look(seen.row, days);
    if (form?.seen !== seen) return;
    if (opened) {
      form = { seen, opened };
      return;
    }
    // What is said about it is on the page.
    const said = notice;
    await closed("closed");
    if (!problem) notice = said;
  }

  /** What is read may be older than what the form showed after someone else was faster. */
  async function readLater(seen: Seen) {
    try {
      const [opened, series] = await Promise.all([
        read(ctx, asked(seen.row, seen.days)),
        seen.series && read(ctx, asked(seen.row, "all")),
      ]);
      if (form?.seen === seen && !form.opened)
        form = { seen: { ...seen, opened, series } };
    } catch {
      // The next change or refresh finds out.
    }
  }

  /** Back to reading after the form. False when the calendar comes next. */
  async function readAgain(
    { seen, opened }: NonNullable<typeof form>,
    result: Result,
    day?: string,
    id = opened?.id,
  ) {
    if (!seen || !opened || subscribing) return false;
    if (result === "closed") {
      const { path, query } = ctx.route;
      if (path !== FORM) {
        // Back. Any other way out leads on.
        if (pendingSubscribe || routeOf(path, query) !== cameFrom) return false;
        ctx.navigate(FORM);
      }
      form = { seen };
      void readLater(seen);
      return true;
    }
    if (result !== "saved" && result !== "moved") return false;
    const before = form;
    if (!(await reloadEvents()) || form !== before) return false;
    const named = (id?: string) => found?.items.filter((row) => row.id === id);
    const [rows = []] = [named(id), named(opened.id)].filter(
      (all) => all?.length,
    );
    const row =
      rows.find((row) => row.recurrence_id === seen.row.recurrence_id) ??
      rows.find((row) => row.start.slice(0, 10) === (day ?? selected)) ??
      rows[0];
    const days = seen.days === "all" || row?.too_often ? "all" : "one";
    const now = row && (await see(row, days, true));
    if (!now?.opened.event || form !== before) return false;
    form = { seen: { ...now, saved: true } };
    ctx.toast(t.done[result]);
    return true;
  }

  /** Reads an event. None when it cannot be opened, which the page then says. */
  async function look(row: Occurrence, days: Days) {
    notice = undefined;
    const current = ++generation;
    opening = true;
    try {
      const opened = await read(ctx, asked(row, days));
      if (current === generation) return opened;
    } catch (error) {
      if (current !== generation) return;
      // What is said about it is on the page.
      listing = undefined;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem && [401, 403].includes(problem.status)) {
        signedOutWhileBusy(problem);
      } else if (problem?.status === 404) {
        await refresh();
        notice = gone(asked(row, days));
      } else
        notice =
          (problem?.status === 400 ? problem.errors[0]?.detail : undefined) ??
          t.notices.openFailed(row.title);
    } finally {
      opening = false;
    }
    return undefined;
  }

  let menus = $state<{ ask: (item: Element, at: Point) => boolean }>();
  let inList = $state<{ ask: (item: Element, at: Point) => boolean }>();
  const askMenu = (item: Element, at: Point) => menus?.ask(item, at) ?? false;
  let inPanel = $state<{ ask: (item: Element, at: Point) => boolean }>();
  const askInPanel = (item: Element, at: Point) =>
    inPanel?.ask(item, at) ?? false;
  const askListed = (item: Element, at: Point) =>
    inList?.ask(item, at) ?? false;
  function addOn(day: string, start?: string) {
    selected = day;
    openForm({ start });
  }
  const menuProps = $derived({
    ctx,
    places: places ?? [],
    events,
    calendar: steps,
    add: addOn,
    open: (event: Occurrence, days: Days) => void open(event, days),
    read: look,
    done: acted,
  });
  /** A menu moved or deleted an event, or found that it cannot. */
  async function acted(
    result: "moved" | "deleted" | "gone" | "changed",
    opened: Opened,
    denied?: ProblemError,
    to?: Calendar,
  ) {
    if (denied) {
      const from = places?.find(({ id }) => id === opened.calendar);
      const one = await lost(ctx, from, to);
      if (one) {
        await refresh();
        if (!problem) notice = t.notices.cannotChange(one.name);
        return;
      }
      clear();
      refuse(denied);
      return;
    }
    // What a person just put somewhere is never hidden from them.
    if (result === "moved") void hiding.reveal(to);
    await refresh();
    if (problem) return;
    if (result === "gone" || result === "changed") listing = undefined;
    if (result === "gone") notice = gone(opened);
    else if (result === "changed")
      notice = t.notices.changedMeanwhile(opened.title);
    else ctx.toast(t.done[result]);
    await tick();
    const place = root?.getRootNode() as Document | ShadowRoot | undefined;
    if (!root?.contains(place?.activeElement ?? null)) focusOn(opened);
  }

  function openSubscribe() {
    rememberHome();
    pendingSubscribe = false;
    subscribeToken += 1;
    subscribing = true;
    if (ctx.route.path !== SUBSCRIBE || ctx.route.query.size > 0)
      ctx.navigate(SUBSCRIBE, { replace: ctx.route.path === FORM });
  }

  /** The page behind the form when it opened. */
  let cameFrom = "/";
  function openForm(what: NonNullable<typeof form>) {
    rememberHome();
    cameFrom = home;
    out = false;
    form = what;
    ctx.navigate(FORM);
  }

  /**
   * The form listens for Back until it is gone from the page. The host takes the route behind it
   * as a step back.
   */
  async function leaveForm() {
    form = undefined;
    await tick();
    if (ctx.signal.aborted || isOpen()) return;
    if (pendingSubscribe) return;
    if (ctx.route.path !== FORM) return;
    ctx.navigate(home, { replace: true });
  }

  /** The calendars in a narrow window. Back closes them first, as it does a form. */
  let panel = $state(false);
  function openPanel() {
    rememberHome();
    panel = true;
    ctx.navigate(FORM);
  }
  async function closePanel() {
    if (!panel) return;
    panel = false;
    await leaveForm();
  }
  // The window became wide, or the page says why there is nothing to choose.
  $effect(() => {
    if (panel && (beside || problem)) void closePanel();
  });

  const refuse = (denied: ProblemError) => (problem = denied);
  const gone = ({ title, recurrence }: Pick<Opened, "title" | "recurrence">) =>
    recurrence === null ? t.notices.eventGone(title) : t.notices.dayGone(title);

  /** Back to where the person came from: the event, New event, or the chosen day. */
  function focusOn(opened: Opened | undefined, importing = false) {
    // The list below a day or a week comes first, because an event was opened there.
    const rows = ["[data-list] [data-event]", "[data-event]"].flatMap(
      (rows) => [...(root?.querySelectorAll<HTMLElement>(rows) ?? [])],
    );
    const named = (row: HTMLElement) => row.dataset["event"] ?? "";
    const target = opened
      ? (rows.find(
          (row) => named(row) === `${opened.id} ${opened.recurrence ?? ""}`,
        ) ??
        rows.find((row) => named(row).startsWith(opened.id + " ")) ??
        root?.querySelector<HTMLElement>(
          '[role="gridcell"] [tabindex="0"], [data-day][tabindex="0"]',
        ) ??
        root?.querySelector<HTMLElement>('[role="region"]'))
      : root?.querySelector<HTMLElement>(
          importing ? "[data-more] button" : "[data-new] button",
        );
    target?.focus();
  }

  async function closed(
    result: Result,
    about?: string | ProblemError,
    calendar?: string,
    /** What the event is called now. */
    id?: string,
  ) {
    const { importing, seen } = form ?? {};
    const opened = form?.opened ?? seen?.opened;
    choosing = undefined;
    if (about instanceof ProblemError) {
      clear();
      refuse(about);
      return;
    }
    if (about) selected = about;
    // What a person just put somewhere is never hidden from them.
    void hiding.reveal(places?.find(({ id }) => id === calendar));
    if (result !== "closed") pendingSubscribe = false;
    if (form?.seen && !reading && (await readAgain(form, result, about, id)))
      return;
    await leaveForm();
    if (subscribing || pendingSubscribe) return;
    const loading = refresh();
    await tick();
    focusOn(opened, importing);
    await loading;
    await tick();
    // The row may be another one now. A person who moved on is left alone.
    const place = root?.getRootNode() as Document | ShadowRoot | undefined;
    if (opened && !root?.contains(place?.activeElement ?? null))
      focusOn(opened);
    if (problem) return;
    const now = id ?? opened?.id;
    if (now && (seen?.saved || result === "saved" || result === "moved"))
      reveal(now, opened?.recurrence);
    if (result === "gone" && opened) notice = gone(opened);
    else if (result === "saved" || result === "moved" || result === "deleted")
      ctx.toast(t.done[result]);
  }

  onMount(() => {
    const startSubscribe = ctx.route.path === SUBSCRIBE;
    if (startSubscribe) {
      subscribeToken += 1;
      subscribing = true;
      // A link opens the fixed route bare: no query, name, colour or fragment.
      ctx.navigate(SUBSCRIBE, { replace: true });
    } else if (ctx.route.path !== FORM) {
      rememberHome(ctx.route.path, ctx.route.query);
    }
    let focused = ctx.window.focused;
    const stop = ctx.window.onStateChange((win) => {
      if (win.focused && !focused) void refresh();
      focused = win.focused;
    });
    function end() {
      clear();
      problem = undefined;
    }
    ctx.signal.addEventListener("abort", end);
    // The first time. A narrow window starts with the day, which shows its hours.
    if (!lastView(ctx.session) && (root?.offsetWidth ?? 0) < 560) view = "day";
    // A form that was open before a reload is empty now.
    if (!startSubscribe && ctx.route.path === FORM)
      ctx.navigate("/", { replace: true });
    link = linked(ctx.route);
    let address = startSubscribe
      ? "/?"
      : ctx.route.path + "?" + ctx.route.query.toString();
    const offRoute = ctx.onRouteChange((route) => {
      const { path, query } = route;
      // Forward leads to a form that is closed.
      if (path !== FORM) panel = false;
      if (path !== FORM && path !== SUBSCRIBE) {
        rememberHome(path, query);
        pendingSubscribe = false;
      }
      if (path === FORM && subscribing) {
        // Back from the form route during subscribe: close and go home.
        void closeSubscribe(true);
      } else if (path === FORM && !form && !panel) {
        void leaveForm();
      }
      if (path === SUBSCRIBE) {
        if (form || dialogOpen() || listing || choosing) {
          pendingSubscribe = true;
        } else {
          const entering = !subscribing;
          if (entering) {
            subscribeToken += 1;
            subscribing = true;
          }
          pendingSubscribe = false;
          const bare = !entering && !query.size;
          if (!bare) ctx.navigate(SUBSCRIBE, { replace: true });
        }
      } else if (path !== FORM && path !== SUBSCRIBE) {
        if (subscribing) void closeSubscribe(false);
      }
      const next =
        path === FORM || path === SUBSCRIBE
          ? address
          : path + "?" + query.toString();
      // Back from the form of an event leads to the link, which was followed already.
      if (next === address) return;
      address = next;
      chosen = undefined;
      link = linked(route);
      if (!link) return;
      listing = undefined;
      // The form asks before it lets go of what was typed. Then this is behind it.
      if (form) rememberHome(path, query);
      void refresh();
    });
    void refresh();
    return () => {
      stop();
      offRoute();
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
{#snippet rows(day: string)}
  <Day
    {day}
    {locale}
    {zone}
    {incomplete}
    places={places ?? []}
    hiding={hidden.length > 0}
    {chosen}
    events={events?.get(day) ?? []}
    open={pick}
  />
{/snippet}
{#snippet add()}
  <span data-new>
    <Button
      variant="primary"
      disabled={!writable}
      aria-label={short ? t.page.newEvent : undefined}
      onclick={() => {
        openForm({});
      }}
    >
      {#if short}<Icon name="plus" />{/if}
      <span bind:this={newWords} class={{ unseen: short }}>
        {t.page.newEvent}
      </span>
    </Button>
  </span>
{/snippet}

{#snippet list()}
  {#if !beside && places && places.length > 1}
    <Button size="sm" data-calendars onclick={openPanel}>
      {t.page.chooseCalendars(hidden.length)}
    </Button>
  {/if}
{/snippet}

{#snippet more()}
  <span data-more>
    <MenuButton
      label={t.page.more}
      icon="more"
      items={[
        {
          id: "import",
          label: t.page.import,
          disabled: !writable,
          onselect: () => {
            openForm({ importing: true });
          },
        },
        {
          id: "refresh",
          label: t.refresh,
          onselect: () => void refresh(),
        },
        {
          id: "connect",
          label: t.page.connect,
          onselect: connectPhone,
        },
        // Whoever has a list of calendars finds this there.
        ...(places?.length === 1 ? places : [])
          .filter((place) => canChange(place) && !place.birthdays)
          .map((place): MenuItem => ({
            id: "recent-" + place.id,
            label: t.recent.in(place.name),
            onselect: () => (recent = place),
          })),
        ...(places?.length === 1 ? places : [])
          .filter(({ birthdays }) => !birthdays)
          .map((place) => ({
            id: place.id,
            label: t.page.saveAsFile(place.name),
            disabled: saving,
            onselect: () => void saveFile(place),
          })),
        ...(member
          ? [
              {
                id: "deleted",
                label: t.page.deletedCalendars,
                onselect: () => (restoring = true),
              },
            ]
          : []),
      ]}
    />
  </span>
{/snippet}

<section
  bind:this={root}
  bind:offsetWidth={width}
  aria-label={t.calendar}
  class={{ beside: beside && !form && !subscribing }}
>
  {#if subscribing}
    {#if problem}
      <div class="main">
        <div class="actions">
          <Button variant="quiet" onclick={() => void refresh()}>
            {t.refresh}
          </Button>
        </div>
        <ProblemView {problem} />
      </div>
    {:else if !listed}
      <div class="main"><Spinner label={t.page.loading} /></div>
    {:else}
      <Subscribe
        {ctx}
        places={places ?? []}
        member={member === true}
        token={subscribeToken}
        outcome={(result: SubscribeOutcome, token: number) => {
          void subscribeOutcome(result, token);
        }}
      />
    {/if}
  {:else if form?.importing}
    <Import
      {ctx}
      places={(places ?? []).filter(canChange)}
      done={(result: Result, denied?: ProblemError, calendar?: string) =>
        void closed(result, denied, calendar)}
    />
  {:else if reading}
    <Details
      {ctx}
      opened={reading}
      series={form?.seen?.series}
      place={openIn}
      {zone}
      {opening}
      edit={() => {
        if (form?.seen?.asks) choosing = form.seen;
        else if (form?.seen) void edit(form.seen);
      }}
      removed={async (result: Outcome, denied?: ProblemError) => {
        const opened = reading;
        await leaveForm();
        await acted(result === "done" ? "deleted" : "changed", opened, denied);
      }}
      done={() => void closed("closed")}
    />
  {:else if form}
    <EventForm
      {ctx}
      day={selected}
      start={form.start}
      {zone}
      places={places ?? []}
      opened={form.opened}
      lost={out}
      stayed={() => {
        pendingSubscribe = false;
      }}
      done={(
        result: Result,
        about?: string | ProblemError,
        calendar?: string,
        id?: string,
      ) => void closed(result, about, calendar, id)}
    />
  {:else}
    {#if beside}
      <aside {@attach itemMenu({ items: ITEMS, ask: askMenu })}>
        {@render add()}
        <Calendars
          places={places ?? []}
          {hidden}
          hide={(place: Calendar, away: boolean) => void hide(place, away)}
          {steps}
          {locale}
          {watching}
          add={member ? () => (naming = {}) : undefined}
          subscribe={member ? openSubscribe : undefined}
        />
      </aside>
    {/if}
    <div class="main">
      <header class={{ narrow, tight }}>
        <h2 aria-live="polite">{narrow ? shortName : name}</h2>
        {#if narrow && !problem}
          {@render list()}
          {@render more()}
        {/if}
        <div bind:this={stepsLine} class="actions">
          <IconButton
            icon="chevron-left"
            label={t.steps.previous[unit]}
            onclick={() => {
              choose(step(-1));
            }}
          />
          <Button
            onclick={() => {
              void toToday();
            }}
          >
            {t.steps.today}
          </Button>
          <IconButton
            icon="chevron-right"
            label={t.steps.next[unit]}
            onclick={() => {
              choose(step(1));
            }}
          />
          {#if narrow && !problem}{@render add()}{/if}
        </div>
        <div class="actions second">
          {#if problem}
            <Button variant="quiet" onclick={() => void refresh()}>
              {t.refresh}
            </Button>
          {:else}
            <RadioGroup
              legend={t.views.legend}
              variant="chips"
              options={views().filter(
                ({ value }) => !narrow || value !== "work",
              )}
              value={shown}
              onchange={show}
            />
          {/if}
          {#if !narrow && !problem}
            {@render more()}
            {#if !beside}{@render add()}{/if}
          {/if}
        </div>
      </header>
      {#if problem}
        <ProblemView {problem} />
      {:else}
        {#if !narrow || zone !== zoneAtFirst}
          <div class="about">
            {#if !narrow}{@render list()}{/if}
            <p>{t.page.localTime(zone)}</p>
          </div>
        {/if}
        {#if notice}<p role="alert">{notice}</p>{/if}
        {#if incomplete}
          <p role="status">
            {t.page.incomplete((places?.length ?? 0) > 1)}
          </p>
        {/if}
        <div class="items" {@attach itemMenu({ items: ITEMS, ask: askMenu })}>
          {#if shown !== "month" && !strip}
            {#if opening}<Spinner label={t.page.opening} />{/if}
            {#if !events}<Spinner label={t.page.loading} />{/if}
            <Hours
              bind:this={hours}
              {days}
              {selected}
              {today}
              {locale}
              {zone}
              {events}
              {incomplete}
              places={places ?? []}
              {chosen}
              {choose}
              enter={(day: string) => void enter(day)}
              open={pick}
              list={(day: string) => {
                if (below) void point();
                else listing = day;
              }}
              add={writable ? addOn : undefined}
            />
            {#if below && events}
              <div class="list" data-list>
                <h3>{fullDay(selected)}</h3>
                {@render rows(selected)}
              </div>
            {/if}
          {:else}
            <div class="view" aria-busy={!events}>
              <Month
                {strip}
                {selected}
                {today}
                {firstDay}
                {locale}
                {events}
                {incomplete}
                places={places ?? []}
                {choose}
                label={name}
              />
              <div class="day">
                <h3>{fullDay(selected)}</h3>
                {#if opening}<Spinner label={t.page.opening} />{/if}
                {#if !events}
                  <Spinner label={t.page.loading} />
                {:else}
                  {@render rows(selected)}
                {/if}
              </div>
            </div>
          {/if}
        </div>
        <ItemMenus bind:this={menus} {...menuProps} />
      {/if}
    </div>
    {#if !beside}
      <Dialog
        bind:open={
          () => panel,
          (open) => {
            if (!open) void closePanel();
          }
        }
        title={t.calendars}
      >
        {#if notice}<p role="alert">{notice}</p>{/if}
        <div {@attach itemMenu({ items: ITEMS, ask: askInPanel })}>
          <Calendars
            places={places ?? []}
            {hidden}
            hide={(place: Calendar, away: boolean) => void hide(place, away)}
            steps={panelSteps}
            {locale}
            {watching}
            add={member
              ? () => void closePanel().then(() => (naming = {}))
              : undefined}
            subscribe={member
              ? () => void closePanel().then(openSubscribe)
              : undefined}
          />
        </div>
        <ItemMenus bind:this={inPanel} {...menuProps} calendar={panelSteps} />
        {#snippet actions()}
          <Button onclick={() => void closePanel()}>{t.close}</Button>
        {/snippet}
      </Dialog>
    {/if}
  {/if}
  {#if naming}
    <Naming
      {ctx}
      places={places ?? []}
      calendar={naming.calendar}
      own={naming.own ?? false}
      done={(saved?: Calendar, denied?: ProblemError) =>
        void named(saved, denied)}
    />
  {/if}
  {#if deleting}
    <DeleteCalendar {ctx} calendar={deleting} done={deleted} />
  {/if}
  {#if addressing}
    <NewAddress
      {ctx}
      calendar={addressing}
      done={(saved?: Calendar, denied?: ProblemError) =>
        void addressed(saved, denied)}
    />
  {/if}
  {#if quitting?.share}
    <LeaveCalendar
      {ctx}
      calendar={quitting}
      share={quitting.share}
      done={left}
    />
  {/if}
  {#if taking}
    <TakeOver {ctx} calendar={taking} done={taken} />
  {/if}
  {#if sharing}
    <ShareCalendar
      {ctx}
      calendar={sharing}
      done={() => {
        sharing = undefined;
        void refresh();
      }}
      onchange={() => void refresh()}
    />
  {/if}
  {#if restoring}
    <Deleted
      {ctx}
      done={(calendar?: Calendar, denied?: ProblemError) =>
        void restored(calendar, denied)}
    />
  {/if}
  {#if recent}
    <Recent
      {ctx}
      calendar={recent}
      done={(outcome: RecentOutcome) => void recentDone(outcome)}
    />
  {/if}
  {#if listing}
    {const day = $derived(listing)}
    <Dialog
      bind:open={
        () => true,
        (open) => {
          if (!open) listing = undefined;
        }
      }
      title={dateFormat(locale, { dateStyle: "full" })(day)}
    >
      <div {@attach itemMenu({ items: ITEMS, ask: askListed })}>
        {@render rows(day)}
      </div>
      <!-- Under a dialog that is open, nothing else can be used: it has its own. -->
      <ItemMenus bind:this={inList} {...menuProps} />
      {#snippet actions()}
        <Button onclick={() => (listing = undefined)}>{t.close}</Button>
      {/snippet}
    </Dialog>
  {/if}
  {#if choosing}
    {const seen = $derived(choosing)}
    <Dialog
      bind:open={
        () => true,
        (open) => {
          if (!open) choosing = undefined;
        }
      }
      title={seen.opened.title}
      description={t.which.description}
    >
      <div class="which">
        <Button variant="primary" onclick={() => void edit(seen)}>
          {t.which.one}
        </Button>
        {#if continues(seen.row, places ?? [])}
          <Button onclick={() => void edit(seen, "following")}>
            {t.which.following}
          </Button>
        {/if}
        <Button onclick={() => void edit(seen, "all")}>{t.which.all}</Button>
      </div>
      {#snippet actions()}
        <Button onclick={() => (choosing = undefined)}>{t.cancel}</Button>
      {/snippet}
    </Dialog>
  {/if}
</section>

<style>
  section {
    container: calendar / inline-size;
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    height: 100%;
    overflow: auto;
    padding: var(--space-4);
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
  }
  .which {
    display: grid;
    gap: var(--space-2);
  }
  header,
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  /* Under a title of any length, the choice of view keeps its place. */
  header:not(.narrow) > .second {
    flex-basis: 100%;
  }
  @container calendar (inline-size >= 70rem) {
    header:not(.narrow) > .second {
      flex-basis: auto;
    }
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
  .about p {
    margin: 0;
  }
  .main {
    display: contents;
  }
  /* Two columns, each as high as the window. What is inside goes by the width of its own. */
  .beside {
    flex-direction: row;
    padding: 0;
    overflow: hidden;
  }
  .beside > .main {
    container: calendar / inline-size;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    padding: var(--space-4);
    overflow: auto;
  }
  aside {
    display: grid;
    flex: none;
    align-content: start;
    gap: var(--space-4);
    box-sizing: border-box;
    width: 16rem;
    padding: var(--space-4);
    overflow: auto;
    border-inline-end: 1px solid var(--line);
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1) var(--space-4);
    justify-content: space-between;
    margin-block: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  /* Holds the menus. The view inside is laid out as if it were not there. */
  .items {
    display: contents;
  }
  .list {
    margin-top: var(--space-4);
  }
  .view {
    display: grid;
    gap: var(--space-4);
  }
  @container calendar (inline-size >= 860px) {
    /* The month takes the height the window has left, and scrolls where its rows do not fit. */
    .view {
      flex: 1 0 auto;
      grid-template-columns: minmax(0, 1fr) min(18rem, 35%);
      align-items: start;
    }
  }
  /* The hours start high: the title shares its line with the menu. */
  .narrow {
    margin-bottom: var(--space-2);
  }
  .narrow h2 {
    flex-basis: 0;
    text-wrap: balance;
  }
  .tight h2 {
    flex-basis: 100%;
    font: var(--type-heading);
  }
  .narrow > .actions {
    flex-basis: 100%;
  }
  .narrow [data-new] {
    position: relative;
    margin-inline-start: auto;
  }
  .narrow [data-new] span {
    display: inline-block;
  }
  /* Still there to be measured, for when they fit again. */
  .unseen {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
    visibility: hidden;
    white-space: nowrap;
  }
</style>
