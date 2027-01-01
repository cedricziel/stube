<script lang="ts">
  import { type ModuleContext } from "@stube/sdk";
  import { RecentlyDeleted } from "@stube/ui";
  import {
    clientOf,
    local,
    nameOf,
    within,
    type Book,
    type RecentOutcome,
    type Schemas,
  } from "./api.ts";
  import { texts } from "./texts/index.ts";

  type Deletion = Schemas["ContactDeletion"];
  const PAGE = 50;

  let {
    ctx,
    book,
    done,
  }: {
    ctx: ModuleContext;
    /** The address book whose deletions are shown. */
    book: Book;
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

  function about(row: Deletion) {
    const on = day.format(new Date(row.kept_at));
    const until = day.format(new Date(row.restorable_until));
    return row.reason === "replaced"
      ? t.replaced(on, clock.format(new Date(row.kept_at)), until)
      : t.deleted(on, until);
  }

  async function load(cursor?: string) {
    const { data } = await client.GET("/api/contacts/v1/books/{id}/deletions", {
      params: {
        path: { id: local(book.id) },
        query: { limit: PAGE, ...(cursor ? { cursor } : {}) },
      },
      signal: within(ctx),
    });
    return data;
  }

  async function restore(row: Deletion, key: string) {
    await client.POST(
      "/api/contacts/v1/books/{id}/deletions/{deletion}/restore",
      {
        params: {
          path: { id: local(book.id), deletion: row.id },
          header: { "Idempotency-Key": key },
        },
        signal: within(ctx),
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
    description: t.description(nameOf(book)),
    none: t.none,
    loadFailed: t.loadFailed,
    tooLate: t.tooLate,
    full: t.full(nameOf(book)),
    unreadable: t.unreadable,
    signedOut: t.signedOut,
    unknown: t.unknown,
    question: t.question,
    replaces: t.replaces,
    confirm: t.confirm,
  }}
  unreadableType="urn:stube:problem:contacts:unreadable"
  signal={ctx.signal}
  {done}
/>
