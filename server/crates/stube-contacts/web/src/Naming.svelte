<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { TextField, tooOldToRepeat } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    clientOf,
    isMine,
    local,
    within,
    type Book,
    type Key,
    type Outcome,
  } from "./api.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    book,
    done,
  }: {
    ctx: ModuleContext;
    /** The address book that gets another name. Without it a new one is added. */
    book: Book | undefined;
    done: (outcome: Outcome, saved?: Book) => void;
  } = $props();
  const t = texts();

  let name = $state(untrack(() => book?.name ?? ""));
  let busy = $state(false);
  /** The request may have arrived, so it is only sent again as it was. */
  let unknown = $state(false);
  let refused = $state.raw<ProblemError>();
  let started: number | undefined;
  let saved: Book | undefined;

  async function save(header: Key) {
    started ??= Date.now();
    if (tooOldToRepeat(started)) {
      started = undefined;
      const detail = t.naming.tooOld;
      throw new ProblemError(
        { title: detail, detail, status: 400 },
        new Response(null, { status: 400 }),
      );
    }
    const more = { body: { name: name.trim() }, signal: within(ctx) };
    const client = clientOf(ctx);
    const { data } = book
      ? await client.PATCH("/api/contacts/v1/books/{id}", {
          params: { path: { id: local(book.id) }, header },
          ...more,
        })
      : await client.POST("/api/contacts/v1/books", {
          params: { header },
          ...more,
        });
    saved = data;
    return undefined;
  }
</script>

<Confirm
  {ctx}
  request={save}
  title={book ? t.naming.rename(book.name) : t.naming.new}
  description={book ? t.naming.aboutRename(!isMine(book)) : t.naming.aboutNew}
  action={book ? t.save : t.naming.add}
  lost={book ? t.naming.lostRename : t.naming.lostNew}
  refused={(problem: ProblemError) => {
    started = undefined;
    refused = problem;
    return problem.errors.some(({ pointer }) => pointer === "/name")
      ? undefined
      : (problem.errors[0]?.detail ?? problem.detail ?? problem.title);
  }}
  bind:busy
  bind:unknown
  done={(outcome: Outcome) => {
    done(outcome, saved);
  }}
>
  <TextField
    label={t.naming.name}
    bind:value={name}
    maxlength={60}
    autocomplete="off"
    disabled={busy || unknown}
    pointer="/name"
    problem={refused}
  />
</Confirm>
