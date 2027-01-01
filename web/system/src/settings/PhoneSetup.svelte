<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Tabs } from "@stube/ui";
  import { copyText } from "../api.ts";
  import { type Device, type PhoneApp, reach, thisDevice } from "./phone.ts";
  import { appNames } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    ctx,
    phone,
    server,
    username,
    password,
  }: {
    ctx: ModuleContext;
    phone: PhoneApp;
    server: string;
    username: string;
    /** The new app password, while it is shown. */
    password?: string;
  } = $props();

  const app = $derived(appNames(ctx)(phone.id));
  const values = $derived([
    [t.phone.server, server],
    [t.phone.username, username],
    ...(password === undefined ? [] : [[t.phone.password, password] as const]),
  ] as const);
  /** A phone saves a new contact where it likes. Only a look in Stube shows where. */
  const contacts = $derived(phone.account === "CardDAV");
  const first = thisDevice();
  const devices: { id: Device; label: string }[] = [
    { id: "iphone", label: t.phone.systems.iphone },
    { id: "android", label: t.phone.systems.android },
    { id: "mac", label: t.phone.systems.mac },
  ];
  devices.sort((a, b) => Number(b.id === first) - Number(a.id === first));
</script>

<dl>
  {#each values as [label, value] (label)}
    <div>
      <dt class="type-meta">{label}</dt>
      <dd>
        <span class="type-code">{value}</span>
        <!-- The dialog has its own button for the password. -->
        {#if value !== password}
          <Button
            size="sm"
            aria-label={t.phone.copyOne(label)}
            onclick={() =>
              void copyText(ctx, value, {
                copied: t.phone.copied(label),
                failed: t.phone.copyFailed(label),
              })}
          >
            {t.phone.copy}
          </Button>
        {/if}
      </dd>
    </div>
  {/each}
</dl>
<p class="type-body muted">{reach(server)}</p>
<Tabs label={t.phone.device} tabs={devices}>
  {#snippet panel(system: Device)}
    {const steps = $derived(
      phone.reminders
        ? t.phone.reminders[system]
        : system === "iphone"
          ? t.phone.iphone(app, phone.account)
          : system === "mac"
            ? t.phone.mac(phone.account)
            : t.phone.android(app, phone.account),
    )}
    {#if system === "android"}
      <p>{t.phone.androidNeeds(phone.account)}</p>
    {/if}
    <ol>
      {#each steps as step (step)}<li>{step}</li>{/each}
      {#if system !== "android" && !phone.reminders}
        <li>{t.phone.use(app, phone.account)}</li>
      {/if}
      {#if contacts}
        <li>
          {t.phone.check}
          {#if system !== "android"}{t.phone.changeDefault(app)}{/if}
        </li>
      {/if}
    </ol>
  {/snippet}
</Tabs>

<style>
  .muted {
    color: var(--ink-muted);
  }

  dl {
    display: grid;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
  }

  dt {
    color: var(--ink-muted);
  }

  dd {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
    margin: 0;
  }

  span {
    overflow-wrap: anywhere;
    user-select: all;
  }

  p {
    margin: 0 0 var(--space-2);
  }

  ol {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding-inline-start: var(--space-5);
  }
</style>
