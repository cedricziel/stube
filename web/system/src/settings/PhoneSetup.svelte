<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Tabs } from "@stube/ui";
  import { copyText } from "../api.ts";
  import { appName } from "../format.ts";
  import type { PhoneApp } from "./phone.ts";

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

  const app = $derived(appName(phone.id));
  const values = $derived([
    ["Server address", server],
    ["Username", username],
    ...(password === undefined ? [] : [["App password", password] as const]),
  ] as const);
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
            aria-label="Copy {label.toLowerCase()}"
            onclick={() =>
              void copyText(ctx, value, {
                copied: `${label} copied.`,
                failed: `The ${label.toLowerCase()} could not be copied. Select it and copy it.`,
              })}
          >
            Copy
          </Button>
        {/if}
      </dd>
    </div>
  {/each}
</dl>
<Tabs
  label="Phone"
  tabs={[
    { id: "iphone", label: "iPhone" },
    { id: "android", label: "Android" },
  ]}
>
  {#snippet panel(system)}
    {#if system === "iphone"}
      <ol>
        <li>
          Open the iPhone’s Settings, then Apps, {app} and {app} Accounts.
        </li>
        <li>
          Tap Add Account, then Add Other Account, then Add {phone.account} Account.
        </li>
        <li>Enter the server address, username and app password, then save.</li>
        <li>In {app}, use Household. Decline any offer to merge or upload.</li>
      </ol>
    {:else}
      <p>
        Android has no {phone.account} account of its own, so it needs an extra app.
      </p>
      <ol>
        <li>Install an app that syncs {phone.account} from your app store.</li>
        <li>
          In that app, add an account with the server address, username and app
          password.
        </li>
        <li>
          Select Household and let the app sync. It then appears in your phone’s
          {app.toLowerCase()} app.
        </li>
      </ol>
    {/if}
  {/snippet}
</Tabs>

<style>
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
