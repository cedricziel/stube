<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    Select,
    TextField,
    tooOldToRepeat,
    unanswered,
  } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import {
    audience,
    at as target,
    clientOf,
    nameOf,
    photoOf,
    read,
    signedOut,
    within,
    type Book,
    type Card,
    type Ref,
  } from "./api.ts";
  import Avatar from "./Avatar.svelte";
  import Choose from "./Choose.svelte";
  import {
    at,
    birthdayOf,
    changesOf,
    check,
    draftOf,
    emptyDraft,
    inWords,
    newEntry,
    newPlace,
    refusalOf,
    type Draft,
    type PlaceDraft,
    type Problems,
    type Result,
  } from "./form.ts";
  import Label from "./Label.svelte";
  import { scaled } from "./photo.ts";
  import Rows from "./Rows.svelte";
  import { texts } from "./texts/index.ts";
  import { phoneLabels, placeLabels } from "./words.ts";

  let {
    ctx,
    card: first,
    places,
    route,
    lost,
    done,
  }: {
    ctx: ModuleContext;
    /** The contact to change. Without it the form makes a new one. */
    card: Card | undefined;
    /** The address books of this person, their own first. */
    places: Book[];
    /** The form's own route, so that Back leads to what is behind it. */
    route: string;
    /** The page behind the form found out that the sign-in ended. */
    lost: boolean;
    /** `saved` names the contact, `denied` the problem that ended the access. */
    done: (result: Result, about?: Ref | ProblemError) => void;
  } = $props();
  const all = texts();
  const t = all.form;

  const uid = $props.id();
  let card = $state.raw(untrack(() => first));
  let chosen = $state(untrack(() => first?.book ?? places[0]?.id ?? ""));
  const book = $derived(places.find(({ id }) => id === chosen));
  const bookName = $derived(book ? nameOf(book) : all.names.shared);
  const draftNow = () =>
    card
      ? draftOf(card.contact, phoneLabels, placeLabels)
      : emptyDraft(phoneLabels, placeLabels);
  /** What the form showed first. Only what differs from it is sent. */
  let before = $state.raw<Draft>(untrack(draftNow));
  let draft = $state<Draft>(untrack(() => structuredClone(before)));
  let problems = $state.raw<Problems>({});
  /** The server's answer to a save that it refused. */
  let refused = $state<string>();
  let sending = $state(false);
  let failed = $state(false);
  /** A request that may have arrived. It is only sent again as it was. */
  let unconfirmed = $state.raw<{
    send: () => Promise<Ref>;
    started: number;
  }>();
  /** Someone else was faster. What this person had typed, in words. */
  let newer = $state.raw<{
    typed: [string, string][];
    /** The person saved without entering anything again. */
    idle?: boolean;
  }>();
  /** The contact is not there any more. What this person had typed, in words. */
  let gone = $state.raw<[string, string][]>();
  /** This page has no sign-in any more. */
  let out = $state(untrack(() => lost));
  /** Whether what was typed may be thrown away. Waits for the person. */
  let leaving = $state.raw<(discard: boolean) => void>();
  let form = $state<HTMLFormElement>();
  let heading = $state<HTMLElement>();

  const locale = $derived(ctx.session.locale);
  const locked = $derived(sending || unconfirmed !== undefined);
  const kept = $derived(card?.contact.unreadable ?? []);
  /** The parts of a name that most people do not have. */
  let moreNames = $state(false);
  let picker = $state<HTMLInputElement>();
  /** A chosen picture is being made smaller. */
  let scaling = $state(false);
  const photo = $derived(
    draft.photo ??
      (card && photoOf(ctx, { ...card, has_photo: card.contact.has_photo })),
  );
  const allNames = $derived(
    moreNames ||
      [before.prefix, before.middle_name, before.suffix, before.name].some(
        Boolean,
      ),
  );
  const months = $derived.by(() => {
    const name = new Intl.DateTimeFormat(locale, {
      month: "long",
      timeZone: "UTC",
    });
    return Array.from({ length: 12 }, (_, month) => ({
      value: String(month + 1),
      label: name.format(new Date(Date.UTC(2000, month, 1))),
    }));
  });
  /** Day, month and year in the order that people here write them. */
  const order = $derived(
    new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "long",
      year: "numeric",
    })
      .formatToParts(0)
      .map(({ type }) => type)
      .filter((type) => ["day", "month", "year"].includes(type)),
  );

  /** The draft that the person gave up. Only what is typed after that counts. */
  let discarded = $state<string>();
  const now = $derived(JSON.stringify(draft));
  const typed = $derived(
    now !== discarded &&
      (Object.keys(changesOf(before, draft)).length > 0 ||
        birthdayOf(draft) === undefined ||
        !!newer?.typed.length),
  );
  $effect(() => {
    if (lost) out = true;
  });

  /** Asks before what was typed is thrown away. A save that runs is waited for. */
  export function mayLeave() {
    if (!typed) return Promise.resolve(!sending);
    leaving?.(false);
    return new Promise<boolean>((resolve) => {
      leaving = (discard) => {
        leaving = undefined;
        if (discard) discarded = now;
        resolve(discard);
      };
    });
  }

  const firstField = () =>
    form?.querySelector<HTMLElement>("input:not([type=file], [type=radio])");

  onMount(() => {
    // A contact is read first. The keyboard of a phone would cover it.
    if (card) heading?.focus();
    else firstField()?.focus();
    const offs = [
      ctx.window.onBeforeClose(mayLeave),
      // On a phone, and in Hub, Back goes to the route before the form.
      ctx.onRouteChange(({ path }) => {
        if (path === route) return;
        if (!typed && !sending && !leaving) {
          done("closed");
          return;
        }
        ctx.navigate(route);
        if (sending) return;
        // Back closes the question first, as Escape does.
        if (leaving) leaving(false);
        else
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

  async function choose() {
    const file = picker?.files?.[0];
    if (!file) return;
    const { photo: _, ...others } = problems;
    problems = others;
    scaling = true;
    try {
      draft.photo = await scaled(file);
    } catch {
      problems = {
        ...others,
        photo: t.photoUnreadable,
      };
    } finally {
      scaling = false;
      // The same file can be chosen again.
      if (picker) picker.value = "";
    }
  }
  async function removePhoto() {
    draft.photo = card?.contact.has_photo ? "" : undefined;
    await tick();
    form?.querySelector<HTMLElement>(".photo button")?.focus();
  }

  /** Leads to what is wrong, and otherwise to the message at the end. */
  async function showProblem() {
    await tick();
    const wrong = form?.querySelector<HTMLElement>('[aria-invalid="true"]');
    (wrong ?? form?.querySelector<HTMLElement>(".end [role=alert]"))?.focus();
  }
  async function focusAlert() {
    await tick();
    form?.querySelector<HTMLElement>("[role=alert]")?.focus();
  }

  /** The request as it is now. Every try sends the same one. */
  function prepare() {
    const key = { "Idempotency-Key": JSON.stringify(crypto.randomUUID()) };
    const changes = changesOf(before, draft);
    const client = clientOf(ctx);
    const old = card;
    const book = chosen;
    const send = async (): Promise<Ref> => {
      if (!old)
        return (
          await client.POST("/api/contacts/v1/cards", {
            params: { header: key },
            body: { book, ...changes },
            signal: within(ctx),
          })
        ).data;
      const header = { ...key, "If-Match": JSON.stringify(old.revision) };
      const { data } = await client.PATCH("/api/contacts/v1/cards/{name}", {
        params: { ...target(old), header },
        body: changes,
        signal: within(ctx),
      });
      return data;
    };
    return { send, started: Date.now() };
  }

  /** What was typed, also before an earlier conflict. */
  const words = () => [
    ...new Map([...(newer?.typed ?? []), ...inWords(before, draft, locale)]),
  ];

  /** Shows the contact as it is now, and what the person has to enter again. */
  async function reload() {
    if (!card) return;
    const typed = words();
    const { photo } = draft;
    card = await read(ctx, card);
    before = draftNow();
    draft = structuredClone(before);
    // Nobody can type a picture again from its description.
    if (photo) draft.photo = photo;
    problems = {};
    newer = { typed };
    void focusAlert();
  }

  async function save() {
    if (sending || scaling) return;
    failed = false;
    refused = undefined;
    out = false;
    if (!card && unconfirmed && tooOldToRepeat(unconfirmed.started)) {
      // It would make a second contact when the first save had worked.
      unconfirmed = undefined;
      refused = t.tooOld;
      return void showProblem();
    }
    if (!unconfirmed) {
      problems = check(draft);
      if (Object.keys(problems).length) return void showProblem();
      if (card && !Object.keys(changesOf(before, draft)).length) {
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
    sending = true;
    try {
      const sent = unconfirmed ?? prepare();
      unconfirmed = sent;
      const { book, href } = await sent.send();
      done("saved", { book, href });
    } catch (error) {
      sending = false;
      if (ctx.signal.aborted) return;
      if (signedOut(error) && !again) unconfirmed = undefined;
      await answer(error);
    }
  }

  async function answer(error: unknown) {
    const problem = error instanceof ProblemError ? error : undefined;
    const status = problem?.status ?? 0;
    if (signedOut(error)) {
      out = true;
      await focusAlert();
    } else if (status === 404 && card) {
      unconfirmed = undefined;
      const typed = words();
      if (!typed.length) done("gone");
      else {
        gone = typed;
        await focusAlert();
      }
    } else if (problem && [403, 404].includes(status)) done("denied", problem);
    else if (status === 412) {
      unconfirmed = undefined;
      sending = true;
      try {
        await reload();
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
      const found = refusalOf(problem, draft);
      problems = found.problems;
      if (status === 507) refused = t.full(bookName);
      else if (status === 413) refused = t.tooLarge;
      else if (found.others.length || !problem.errors.length)
        refused = `${problem.title}. ${found.others.join(" ") || (problem.detail ?? t.nothingSaved)}`;
      void showProblem();
    } else {
      failed = true;
      void showProblem();
    }
  }
</script>

<!-- Back in a desktop browser leaves the whole page. -->
<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (typed) event.preventDefault();
  }}
/>
{#snippet text(
  field: "first_name" | "last_name" | "prefix" | "middle_name" | "suffix",
)}
  <TextField
    label={all.fields[field]}
    bind:value={draft[field]}
    disabled={kept.includes("name_parts")}
    description={kept.includes("name_parts") ? all.contact.otherApp : undefined}
    maxlength={256}
    autocomplete="off"
    error={problems[field]}
  />
{/snippet}
{#snippet picture()}
  <section class="photo" aria-label={t.photo}>
    <Avatar name={card?.contact.name ?? ""} {photo} large />
    <div class="choice">
      <input
        bind:this={picker}
        type="file"
        accept="image/*"
        aria-label={t.photoFile}
        hidden
        onchange={choose}
      />
      <Button
        disabled={locked}
        loading={scaling}
        onclick={() => picker?.click()}
      >
        {photo ? t.changePhoto : t.choosePhoto}
      </Button>
      {#if photo}
        <Button
          variant="quiet"
          disabled={locked || scaling}
          onclick={removePhoto}
        >
          {t.removePhoto}
        </Button>
      {/if}
      {#if problems["photo"]}
        <p class="failed" role="alert">{problems["photo"]}</p>
      {/if}
    </div>
  </section>
{/snippet}
{#snippet entered(words: [string, string][])}
  {#if words.length}
    <p>{t.entered}</p>
    <dl>
      {#each words as [name, text] (name)}
        <dt>{name}</dt>
        <dd>{text}</dd>
      {/each}
    </dl>
  {/if}
{/snippet}
<form
  bind:this={form}
  novalidate
  aria-labelledby="contact-form-title"
  onsubmit={(event) => {
    event.preventDefault();
    void save();
  }}
>
  <h2 id="contact-form-title" bind:this={heading} tabindex="-1">
    <bdi>{card ? card.contact.name : t.new}</bdi>
  </h2>
  {#if gone}
    <div role="alert" class="newer" tabindex="-1">
      <p>
        {t.gone}
      </p>
      {@render entered(gone)}
    </div>
  {:else}
    {#if newer}
      <div role="alert" class="newer" tabindex="-1">
        <p>
          {t.newer}
        </p>
        {@render entered(newer.typed)}
        {#if newer.idle}
          <p>
            {t.idle}
          </p>
        {/if}
      </div>
    {/if}
    <fieldset disabled={locked}>
      {#if !card && places.length > 1}
        <Choose {places} disabled={locked} bind:value={chosen} />
      {/if}
      <p class="hint">
        <b>{bookName}.</b>
        {audience(book)}
      </p>
      {#if card}{@render picture()}{/if}
      <section aria-label={t.nameSection}>
        <h3>{t.nameSection}</h3>
        <div class="pair">
          {#if allNames}{@render text("prefix")}{/if}
          {@render text("first_name")}
          {#if allNames}{@render text("middle_name")}{/if}
          {@render text("last_name")}
          {#if allNames}
            {@render text("suffix")}
            <TextField
              label={all.fields.name}
              bind:value={draft.name}
              disabled={kept.includes("name")}
              description={kept.includes("name")
                ? all.contact.otherApp
                : t.nameEmpty}
              maxlength={256}
              autocomplete="off"
              error={problems["name"]}
            />
          {/if}
          <TextField
            label={all.fields.company}
            bind:value={draft.company}
            disabled={kept.includes("company")}
            description={kept.includes("company")
              ? all.contact.otherApp
              : undefined}
            maxlength={256}
            autocomplete="off"
            error={problems["company"]}
          />
          <TextField
            label={all.fields.job_title}
            bind:value={draft.job_title}
            disabled={kept.includes("job_title")}
            description={kept.includes("job_title")
              ? all.contact.otherApp
              : undefined}
            maxlength={256}
            autocomplete="off"
            error={problems["job_title"]}
          />
        </div>
        {#if !allNames}
          <span>
            <Button
              size="sm"
              disabled={locked}
              onclick={async () => {
                moreNames = true;
                await tick();
                firstField()?.focus();
              }}
            >
              {t.moreNames}
            </Button>
          </span>
        {/if}
      </section>
      <!-- The name of a new contact is in reach without scrolling. -->
      {#if !card}{@render picture()}{/if}
      <Rows
        words={t.phones}
        disabled={locked}
        bind:rows={draft.phones}
        add={() => newEntry(draft.phones.length ? "home" : "mobile")}
      >
        {#snippet row(phone: Draft["phones"][number])}
          <TextField
            label={t.phones.value}
            type="tel"
            bind:value={phone.value}
            maxlength={64}
            autocomplete="off"
            error={problems[at(phone, "value")]}
          />
          <Label
            row={phone}
            known={phoneLabels}
            disabled={locked}
            error={problems[at(phone, "label")]}
          />
        {/snippet}
      </Rows>
      <Rows
        words={t.emails}
        disabled={locked}
        bind:rows={draft.emails}
        add={() => newEntry(draft.emails.length ? "work" : "home")}
      >
        {#snippet row(email: Draft["emails"][number])}
          <TextField
            label={t.emails.value}
            type="email"
            bind:value={email.value}
            maxlength={256}
            autocomplete="off"
            error={problems[at(email, "value")]}
          />
          <Label
            row={email}
            known={placeLabels}
            disabled={locked}
            error={problems[at(email, "label")]}
          />
        {/snippet}
      </Rows>
      <Rows
        words={t.addresses}
        disabled={locked}
        bind:rows={draft.addresses}
        add={() => newPlace(draft.addresses.length ? "work" : "home")}
      >
        {#snippet row(place: PlaceDraft)}
          <div class="wide">
            <TextField
              label={all.address.street}
              rows={2}
              bind:value={place.street}
              maxlength={500}
              autocomplete="off"
              error={problems[at(place, "street")]}
            />
          </div>
          {#each ["extended", "po_box", "postal_code", "city", "region", "country"] as const as part (part)}
            <!-- Few people have these. The street can hold them for the others. -->
            {#if !["extended", "po_box"].includes(part) || before.addresses.some((old) => old.key === place.key && old[part as "extended" | "po_box"])}
              <TextField
                label={all.address[part]}
                bind:value={place[part]}
                maxlength={500}
                autocomplete="off"
                error={problems[at(place, part)]}
              />
            {/if}
          {/each}
          <Label
            row={place}
            known={placeLabels}
            disabled={locked}
            error={problems[at(place, "label")]}
          />
        {/snippet}
      </Rows>
      <section aria-label={t.birthday}>
        <h3>{t.birthday}</h3>
        {#if kept.includes("birthday")}
          <p class="hint">{t.keptAsIs}</p>
        {:else}
          <div class="date">
            {#each order as part (part)}
              {#if part === "month"}
                <Select
                  label={t.month}
                  placeholder={t.noMonth}
                  options={[{ value: "", label: t.noMonth }, ...months]}
                  disabled={locked}
                  bind:value={draft.month}
                />
              {:else if part === "day"}
                <TextField
                  label={t.day}
                  inputmode="numeric"
                  maxlength={2}
                  autocomplete="off"
                  bind:value={draft.day}
                  error={problems["birthday"] && " "}
                  aria-describedby={problems["birthday"] && `${uid}-birthday`}
                />
              {:else}
                <TextField
                  label={t.year}
                  inputmode="numeric"
                  maxlength={4}
                  autocomplete="off"
                  placeholder={t.optional}
                  bind:value={draft.year}
                />
              {/if}
            {/each}
          </div>
          {#if problems["birthday"]}
            <p class="failed" id="{uid}-birthday">{problems["birthday"]}</p>
          {/if}
        {/if}
      </section>
      <TextField
        label={all.fields.notes}
        rows={4}
        bind:value={draft.notes}
        disabled={kept.includes("notes")}
        description={kept.includes("notes") ? all.contact.otherApp : undefined}
        maxlength={20000}
        error={problems["notes"]}
      />
    </fieldset>
  {/if}
  <div class="end">
    {#if out}
      <p role="alert" class="failed" tabindex="-1">
        {t.out}
      </p>
    {:else if refused !== undefined || failed}
      <p role="alert" class="failed" tabindex="-1">
        {#if refused}
          {refused}
        {:else if unconfirmed}
          {card ? t.changeUnknown : t.addUnknown}
        {:else}
          {t.failed}
        {/if}
      </p>
    {/if}
  </div>
  <div class="actions">
    {#if !gone}
      <Button type="submit" variant="primary" loading={sending || scaling}>
        {unconfirmed && !sending ? all.tryAgain : all.save}
      </Button>
    {/if}
    <Button
      disabled={sending}
      onclick={async () => {
        if (gone) done("gone");
        else if (await mayLeave()) done("closed");
      }}
    >
      {gone || (unconfirmed && !sending) ? all.close : all.cancel}
    </Button>
  </div>
</form>
{#if leaving}
  {const answer = $derived(leaving)}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) answer(false);
      }
    }
    title={t.discardTitle}
    description={t.discardAbout}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          answer(false);
        }}
      >
        {t.keepEditing}
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          answer(true);
        }}
      >
        {t.discard}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  form {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 40rem;
    margin-inline: auto;
  }
  h2,
  h3,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
    overflow-wrap: anywhere;
  }
  h2:focus {
    outline: none;
  }
  h3 {
    font: var(--type-label);
    color: var(--ink-muted);
  }
  fieldset {
    display: grid;
    gap: var(--space-5);
    min-inline-size: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  section {
    display: grid;
    gap: var(--space-3);
    min-inline-size: 0;
  }
  .photo {
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-4);
  }
  @container person (inline-size < 560px) {
    .photo {
      /* Its letters are large for the circle, so it is the circle that grows with the text. */
      --avatar: calc(var(--space-12) * clamp(1, var(--text-scale, 1), 1.25));
      --avatar-font: var(--type-title);
      --avatar-letters: calc(var(--space-12) * 0.46);
    }
  }
  .choice {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .choice p {
    flex-basis: 100%;
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(12rem, 100%), 1fr));
    align-items: start;
    gap: var(--space-3);
  }
  .date {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(5.8em, 100%), 1fr));
    align-items: start;
    gap: var(--space-3);
  }
  .wide {
    grid-column: 1 / -1;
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
  .hint {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .end {
    display: grid;
    gap: var(--space-3);
  }
  .failed {
    color: var(--danger);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    /* In reach from every field. The pane around the form has this padding. */
    position: sticky;
    inset-block-end: calc(-1 * var(--space-4));
    margin-block-end: calc(-1 * var(--space-4));
    padding-block: var(--space-3);
    border-block-start: 1px solid var(--line);
    background: var(--surface);
    /* The form goes on under the arrows above the keyboard, which one can see through. */
    box-shadow:
      0 var(--space-12) var(--surface),
      0 calc(2 * var(--space-12)) var(--surface),
      0 calc(3 * var(--space-12)) var(--surface);
  }
  /* What has the focus is above that line. */
  fieldset :global(:is(input, textarea, button, [role="combobox"])) {
    scroll-margin-block-end: 5rem;
  }
  /* A phone held sideways has room only for the field above its keyboard. With large text, here
     measured in its own size, the buttons are in two lines and leave little of a small phone. */
  @container person (block-size < 8rem) or (inline-size < 12em) {
    .actions {
      position: static;
    }
    fieldset :global(:is(input, textarea, button, [role="combobox"])) {
      scroll-margin-block-end: 0;
    }
  }
</style>
