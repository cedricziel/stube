<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, ProgressBar, RadioGroup } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import { alsoFor, audience, FORM, signedOut, type Calendar } from "./api.ts";
  import Choose from "./Choose.svelte";
  import type { Result } from "./form.ts";
  import {
    leftOut,
    MAX_BYTES,
    send,
    type LeftOut,
    type Report,
  } from "./import.ts";

  let {
    ctx,
    places,
    done,
  }: {
    ctx: ModuleContext;
    /** The calendars that this person can change, their own first. */
    places: Calendar[];
    /** `denied` carries the problem that ended the access. */
    /** `calendar` is the ID of the one that the events are in. */
    done: (result: Result, denied?: ProblemError, calendar?: string) => void;
  } = $props();

  let chosen = $state(untrack(() => places[0]?.id ?? ""));
  /** The file as it was when it was chosen. The import sends what the preview read. */
  let file = $state.raw<{ name: string; bytes: ArrayBuffer }>();
  let withPrivate = $state(false);
  let different = $state<"keep" | "replace">("keep");
  let preview = $state.raw<Report>();
  let result = $state.raw<Report>();
  let checking = $state(false);
  let storing = $state(false);
  /** The import may have worked. It is only sent again as it was. */
  let unconfirmed = $state(false);
  let failed = $state<string>();
  /** Sending the same again can help. */
  let again = $state(false);
  let picker = $state<HTMLInputElement>();
  let view = $state<HTMLElement>();
  let running: AbortController | undefined;

  const place = $derived(places.find(({ id }) => id === chosen));
  const locked = $derived(storing || unconfirmed);
  const numbers = $derived(new Intl.NumberFormat(ctx.session.locale));
  const events = (count: number) =>
    `${numbers.format(count)} ${count === 1 ? "event" : "events"}`;
  /** How many events the import would write. */
  const total = $derived(
    preview
      ? preview.new + (different === "replace" ? preview.different : 0)
      : 0,
  );

  async function focus(selector: string) {
    await tick();
    view?.querySelector<HTMLElement>(selector)?.focus();
  }

  onMount(() => {
    void focus("h2");
    const offs = [
      ctx.window.onBeforeClose(() => !storing),
      // On a phone, and in Hub, Back goes to the route before this one.
      ctx.onRouteChange(({ path }) => {
        if (path === FORM) return;
        if (storing) ctx.navigate(FORM);
        else close();
      }),
    ];
    return () => {
      running?.abort();
      for (const off of offs) off();
    };
  });

  const close = () => {
    if (result || unconfirmed) done("imported", undefined, chosen);
    else done("closed");
  };

  async function choose(picked: File) {
    running?.abort();
    preview = undefined;
    failed = undefined;
    file = undefined;
    withPrivate = false;
    different = "keep";
    if (picked.size > MAX_BYTES) {
      fail(
        "This file is larger than 32 MiB. Save a shorter time from the other calendar.",
      );
      return;
    }
    try {
      file = { name: picked.name, bytes: await picked.arrayBuffer() };
    } catch {
      fail("This file could not be read. Choose it again.");
      return;
    }
    await check();
  }

  function fail(message: string, repeat = false) {
    failed = message;
    again = repeat;
    void focus('[role="alert"]');
  }

  /** Reads the file on the server, which stores nothing of it. */
  async function check() {
    if (!file) return;
    running?.abort();
    const run = (running = new AbortController());
    preview = undefined;
    failed = undefined;
    checking = true;
    try {
      const report = await send(
        ctx,
        chosen,
        file.bytes,
        { dry_run: true, include_private: withPrivate },
        run.signal,
      );
      if (run.signal.aborted) return;
      preview = report;
    } catch (error) {
      if (!run.signal.aborted) refused(error);
    } finally {
      if (running === run) checking = false;
    }
  }

  async function store() {
    if (!file || storing) return;
    failed = undefined;
    storing = true;
    try {
      result = await send(ctx, chosen, file.bytes, {
        replace: different === "replace",
        include_private: withPrivate,
      });
      unconfirmed = false;
      void focus("h2");
    } catch (error) {
      refused(error, true);
    } finally {
      storing = false;
    }
  }

  function refused(error: unknown, stored = false) {
    if (ctx.signal.aborted) return;
    const problem = error instanceof ProblemError ? error : undefined;
    const status = problem?.status ?? 0;
    if (signedOut(error))
      fail(
        "You are signed out, so nothing can be imported here. Reload the page, sign in again and choose the file again. Events that are already there are not added twice.",
      );
    else if (problem && [401, 403, 404].includes(status))
      done("denied", problem);
    else if (problem && [400, 413, 429, 507].includes(status)) {
      // An answer from before the first event was stored.
      const text = problem.errors[0]?.detail ?? problem.detail ?? problem.title;
      fail(text, true);
    } else if (stored) {
      unconfirmed = true;
      fail(
        "No answer arrived, so the events may already be in the calendar. Try again: events that are already there are not added twice.",
        true,
      );
    } else
      fail(
        "Could not check the file. Check your connection and try again. Nothing was imported.",
        true,
      );
  }
</script>

<!-- Back in a desktop browser leaves the whole page. -->
<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (locked) event.preventDefault();
  }}
/>
{#snippet reasons(groups: LeftOut[])}
  {#if groups.length}
    <div class="group">
      <h3>Left out</h3>
      {#each groups as group (group.reason)}
        {@const { what, why } = leftOut(group, numbers.format(group.count))}
        {@const more = group.count - group.parts.length}
        <details>
          <summary>{what}</summary>
          <p class="about">{why}</p>
          <ul>
            {#each group.parts as { line, title } (line)}
              <li>
                <span class="about">Line {numbers.format(line)}</span>
                <bdi>{title ?? "Without a title"}</bdi>
              </li>
            {/each}
          </ul>
          {#if more > 0}<p class="about">and {numbers.format(more)} more</p>{/if}
        </details>
      {/each}
    </div>
  {/if}
{/snippet}
<div class="import" data-import-page bind:this={view}>
  {#if result}
    <h2 tabindex="-1">Import finished</h2>
    <div class="group">
      <p><b>{events(result.new)} added to {place?.name}</b></p>
      {#if result.replaced}<p>{events(result.replaced)} replaced</p>{/if}
      {#if result.same}
        <p>
          {events(result.same)}
          {result.same === 1 ? "was" : "were"} already there
        </p>
      {/if}
      {#if result.different > result.replaced}
        <p>
          {events(result.different - result.replaced)} kept as in Stube, although
          the file differs
        </p>
      {/if}
    </div>
    {@render reasons(result.left_out)}
    <div class="actions">
      <Button variant="primary" onclick={close}>Show calendar</Button>
    </div>
  {:else}
    <h2 tabindex="-1">Import a calendar</h2>
    <p>
      In your other calendar, export the calendar as an .ics file. Choose that
      file here. You see what it would add before anything is saved.
    </p>
    {#if places.length > 1}
      <Choose
        label="Import into"
        {places}
        disabled={locked}
        bind:value={
          () => chosen,
          (id: string) => {
            chosen = id;
            withPrivate = false;
            different = "keep";
            void check();
          }
        }
      />
    {/if}
    <p class="about">{audience(place, "these events")}</p>
    <div class="file">
      <!-- By its ending only: phones and servers disagree on the type of such a file. -->
      <input
        bind:this={picker}
        hidden
        type="file"
        accept=".ics"
        aria-label="Calendar file"
        onchange={(event) => {
          const picked = event.currentTarget.files?.[0];
          if (picked) void choose(picked);
          // The same file can be chosen again after it was saved again.
          event.currentTarget.value = "";
        }}
      />
      <Button
        variant={file ? "secondary" : "primary"}
        disabled={locked}
        onclick={() => picker?.click()}
      >
        {file ? "Choose another file" : "Choose file"}
      </Button>
      {#if file}<bdi>{file.name}</bdi>{/if}
    </div>
    <div role="status" class="group">
      {#if checking}
        <ProgressBar label="Reading the file" />
        <p>Reading the file. Nothing is saved yet.</p>
      {:else if storing}
        <ProgressBar label="Importing" />
        <p>Importing {events(total)}. This can take a minute.</p>
      {:else if preview}
        <p>
          <b>
            {preview.new
              ? `${numbers.format(preview.new)} new ${preview.new === 1 ? "event" : "events"}`
              : "No new events"}
          </b>
        </p>
        {#if preview.same}
          <p>
            {events(preview.same)}
            {preview.same === 1 ? "is" : "are"} already there
          </p>
        {/if}
      {/if}
    </div>
    {#if preview}
      {#if preview.different}
        <RadioGroup
          legend={`${events(preview.different)} ${preview.different === 1 ? "is" : "are"} already there, but the file differs`}
          options={[
            {
              value: "keep",
              label: "Keep them as in Stube",
              disabled: locked,
            },
            {
              value: "replace",
              label: "Replace them with the file",
              description:
                "Changes made in Stube since then are lost" +
                `${alsoFor(place)}.`,
              disabled: locked,
            },
          ]}
          bind:value={different}
        />
      {/if}
      {#if place?.seen_by !== "you" && preview.private}
        <Checkbox
          label={`Also import ${events(preview.private)} marked private`}
          description="They are not private any more then."
          disabled={locked}
          checked={withPrivate}
          onchange={(include: boolean) => {
            withPrivate = include;
            void check();
          }}
        />
      {/if}
      {@render reasons(preview.left_out)}
    {/if}
    {#if failed}<p role="alert" class="failed" tabindex="-1">{failed}</p>{/if}
    <div class="actions">
      {#if failed && again && file}
        <Button
          variant="primary"
          loading={checking || storing}
          onclick={() => void (preview ? store() : check())}
        >
          Try again
        </Button>
      {:else if preview && total}
        <Button
          variant="primary"
          loading={storing}
          onclick={() => void store()}
        >
          Import {events(total)}
        </Button>
      {:else if preview && !failed}
        <p class="about">Nothing to import</p>
      {/if}
      <Button disabled={storing} onclick={close}>
        {unconfirmed ? "Close" : "Cancel"}
      </Button>
    </div>
  {/if}
</div>

<style>
  .import {
    display: grid;
    gap: var(--space-4);
    max-width: 34rem;
    margin-inline: auto;
  }
  h2,
  h3,
  p {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
  }
  h3 {
    font: var(--type-heading);
  }
  h2:focus {
    outline: none;
  }
  .group {
    display: grid;
    gap: var(--space-2);
  }
  .group:empty {
    display: none;
  }
  .file,
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  bdi {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .about {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  summary {
    padding-block: var(--space-2);
    cursor: pointer;
  }
  ul {
    display: grid;
    gap: var(--space-1);
    max-height: 16rem;
    margin: var(--space-2) 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: 6rem minmax(0, 1fr);
    gap: var(--space-2);
  }
  .failed {
    color: var(--danger);
  }
</style>
