<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel, type AccessGained } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import { calendars, type Calendar } from "./api.ts";
  import { texts } from "./texts/index.ts";

  const t = texts().sharing;
  let {
    ctx,
    calendar,
    done,
    onchange,
  }: {
    ctx: ModuleContext;
    /** A calendar of this person's own. */
    calendar: Calendar;
    done: () => void;
    /** Someone gained or lost it. That can be after this dialog was closed. */
    onchange: () => void;
  } = $props();
  const { id, name } = untrack(() => calendar);
  /** Others may have added events since the page was loaded. Not known until the answer. */
  let events = $state<number>();
  const locale = $derived(ctx.session.locale);
  const formats = {
    date: (iso: string) =>
      new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(
        new Date(iso),
      ),
  };
  onMount(async () => {
    try {
      events = (await calendars(ctx)).find((one) => one.id === id)?.events;
    } catch {
      // The question says "all events" then.
    }
  });
</script>

<Dialog
  bind:open={
    () => true,
    (open) => {
      if (!open) done();
    }
  }
  title={t.title(name)}
  description={t.description}
>
  <SharePanel
    {ctx}
    object={id}
    {formats}
    roles={t.roles}
    links={false}
    everyone
    changeRoles
    heading={false}
    confirmShare={(gained: AccessGained) =>
      t.gains(gained, name, events, events?.toLocaleString(locale) ?? "")}
    confirmRemove={t.loses}
    {onchange}
  />
  {#snippet actions()}
    <Button variant="primary" onclick={done}>{t.done}</Button>
  {/snippet}
</Dialog>
