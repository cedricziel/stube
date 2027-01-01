<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, SharePanel, type AccessGained } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import { calendars, subscribed, type Calendar } from "./api.ts";
  import { texts } from "./texts/index.ts";

  const all = texts();
  const t = all.sharing;
  const feedText = all.subscription.sharing;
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
  const feed = untrack(() => subscribed(calendar));
  const roles = feed ? { viewer: t.roles.viewer } : t.roles;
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
  description={feed ? feedText.description : t.description}
>
  <SharePanel
    {ctx}
    object={id}
    {formats}
    {roles}
    links={false}
    everyone
    changeRoles={!feed}
    heading={false}
    confirmShare={(gained: AccessGained) =>
      (feed ? feedText.gains : t.gains)(
        gained,
        name,
        events,
        events?.toLocaleString(locale) ?? "",
      )}
    confirmRemove={t.loses}
    {onchange}
  />
  {#snippet actions()}
    <Button variant="primary" onclick={done}>{t.done}</Button>
  {/snippet}
</Dialog>
