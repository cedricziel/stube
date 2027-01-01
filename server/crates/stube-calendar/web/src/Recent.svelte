<script lang="ts">
  import { type ModuleContext } from "@stube/sdk";
  import { RecentlyDeleted } from "@stube/ui";
  import type { Calendar, RecentOutcome } from "./api.ts";
  import { clientOf, local, type Schemas } from "./client.ts";
  import { today } from "./month.ts";
  import { texts } from "./texts/index.ts";

  type Deletion = Schemas["EventDeletion"];
  const PAGE = 50;

  let {
    ctx,
    calendar,
    done,
  }: {
    ctx: ModuleContext;
    /** The calendar whose deletions are shown. */
    calendar: Calendar;
    done: (outcome: RecentOutcome) => void;
  } = $props();

  const t = texts().recent;
  const client = $derived(clientOf(ctx));
  const locale = $derived(ctx.session.locale);
  const zone = $derived(ctx.session.timeZone);
  const day = $derived(
    new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "long",
      timeZone: zone,
    }),
  );
  const clock = $derived(
    new Intl.DateTimeFormat(locale, { timeStyle: "short", timeZone: zone }),
  );

  /** The day of an event, which is the same in every time zone when it has no time. */
  function dayOf(startsAt: string | null) {
    if (!startsAt) return null;
    const at = new Date(startsAt);
    if (Number.isNaN(at.getTime())) return null;
    const timeZone = startsAt.includes("T") ? zone : "UTC";
    const year = new Intl.DateTimeFormat("en", {
      year: "numeric",
      timeZone,
    }).format(at);
    return new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "long",
      ...(year === today(zone).slice(0, 4) ? {} : { year: "numeric" }),
      timeZone,
    }).format(at);
  }

  function about(row: Deletion) {
    const on = day.format(new Date(row.kept_at));
    const until = day.format(new Date(row.restorable_until));
    const event = dayOf(row.starts_at);
    return row.reason === "replaced"
      ? t.replaced(on, clock.format(new Date(row.kept_at)), event, until)
      : t.deleted(on, event, until);
  }

  async function load(cursor?: string) {
    const { data } = await client.GET(
      "/api/calendar/v1/calendars/{id}/deletions",
      {
        params: {
          path: { id: local(calendar.id) },
          query: { limit: PAGE, ...(cursor ? { cursor } : {}) },
        },
      },
    );
    return data;
  }

  async function restore(row: Deletion, key: string) {
    await client.POST(
      "/api/calendar/v1/calendars/{id}/deletions/{deletion}/restore",
      {
        params: {
          path: { id: local(calendar.id), deletion: row.id },
          header: { "Idempotency-Key": key },
        },
      },
    );
  }
</script>

<RecentlyDeleted
  {load}
  {restore}
  {about}
  asks={(row: Deletion) => row.reason === "replaced"}
  texts={{
    title: t.title,
    description: t.description(calendar.name),
    none: t.none,
    loadFailed: t.loadFailed,
    tooLate: t.tooLate,
    full: t.full(calendar.name),
    unreadable: t.unreadable,
    signedOut: t.signedOut,
    unknown: t.unknown,
    question: t.question,
    replaces: t.replaces,
    confirm: t.confirm,
  }}
  unreadableType="urn:stube:problem:calendar:unreadable"
  signal={ctx.signal}
  {done}
/>
