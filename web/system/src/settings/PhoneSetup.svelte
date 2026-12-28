<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Tabs } from "@stube/ui";
  import { copyText } from "../api.ts";
  import { appName } from "../format.ts";
  import { type Device, type PhoneApp, reach, thisDevice } from "./phone.ts";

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
  /** Apple names these steps differently in its two apps. */
  const words = $derived(
    phone.account === "CardDAV"
      ? { accounts: "Contact Accounts", other: "Other" }
      : { accounts: "Calendar Accounts", other: "Add Other Account" },
  );
  const kinds = $derived(app === "Calendar" ? "events" : "contacts");
  const use = $derived(
    `In ${app}, use Private for your own ${kinds} and Household for shared ones. Decline any offer to merge or upload.`,
  );
  /** A phone saves a new contact where it likes. Only a look in Stube shows where. */
  const check = $derived(
    phone.account === "CardDAV"
      ? "Save a test contact on the device, then look in Stube whether it is in Private or in Household."
      : undefined,
  );
  const first = thisDevice();
  const devices: { id: Device; label: string }[] = [
    { id: "iphone", label: "iPhone" },
    { id: "android", label: "Android" },
    { id: "mac", label: "Mac" },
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
<p class="type-meta">{reach(server)}</p>
<Tabs label="Device" tabs={devices}>
  {#snippet panel(system)}
    {#if system === "iphone"}
      <ol>
        <li>
          Open the iPhone’s Settings, then Apps, {app} and {words.accounts}.
        </li>
        <li>
          Tap Add Account, then {words.other}, then Add {phone.account} Account.
        </li>
        <li>Enter the server address, username and app password, then save.</li>
        <li>{use}</li>
        {#if check}
          <li>
            {check} To change it, choose another Default Account in the settings of
            {app}.
          </li>
        {/if}
      </ol>
    {:else if system === "mac"}
      <ol>
        <li>Open System Settings on the Mac, then Internet Accounts.</li>
        <li>
          Click Add Account, then Add Other Account, then {phone.account} account.
        </li>
        <li>
          Enter the username, app password and server address. If the Mac asks
          for an account type, choose Manual.
        </li>
        <li>{use}</li>
        {#if check}
          <li>
            {check} To change it, choose another Default Account in the settings of
            {app}.
          </li>
        {/if}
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
          Select Private and Household and let the app sync. They then appear in
          your phone’s {app.toLowerCase()} app.
        </li>
        {#if check}<li>{check}</li>{/if}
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
