<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, explain, listAll } from "../api.ts";
  import { dateTime, scopeApps } from "../format.ts";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword } from "./api.ts";
  import { leaveFor } from "./leave.ts";
  import { canSetUp, deviceName, phoneAccount, thisDevice } from "./phone.ts";

  let {
    ctx,
    passwords = $bindable(),
  }: {
    ctx: ModuleContext;
    /** The account's app passwords; read again when a setup starts or ends. */
    passwords: AppPassword[];
  } = $props();

  const here = canSetUp();
  const android = thisDevice() === "android";
  let open = $state(false);
  let name = $state("");
  /** The household's apps that a device can sync. */
  let apps: readonly string[] = $state([]);
  const chosen = new SvelteSet<string>();
  /** The link is for the camera of another device instead of this one. */
  let other = $state(false);
  let code: { readonly svg: string; readonly until: string } | null =
    $state(null);
  let expired = $state(false);
  let expiry: ReturnType<typeof setTimeout> | undefined;
  let busy = $state(false);
  let refusal: string | null = $state(null);

  /** The device's connections. Two made by hand open one app each. */
  const connected = $derived(
    passwords.filter(
      (p) =>
        p.household_id === ctx.session.householdId &&
        p.name.toLowerCase() === name.trim().toLowerCase() &&
        scopeApps(p.scopes).some((app) => apps.includes(app)),
    ),
  );
  /** Those that the new one ends: none that an app not chosen now still needs. */
  const replaced = $derived(
    connected.filter((p) =>
      scopeApps(p.scopes).every((app) => chosen.has(app)),
    ),
  );

  const readPasswords = (): Promise<AppPassword[]> =>
    listAll<AppPassword>(ctx.api, "/me/app-passwords", ctx.signal);

  async function start(forOther: boolean, kept?: string): Promise<void> {
    other = forOther;
    forget();
    busy = true;
    refusal = null;
    try {
      const [modules, own] = await Promise.all([
        listAll<{
          id: string;
          enabled: boolean;
          protocols?: readonly string[];
        }>(ctx.api, "/household/modules", ctx.signal),
        readPasswords(),
      ]);
      passwords = own;
      apps = modules
        .filter((m) => m.enabled && phoneAccount(m.protocols ?? []))
        .map((m) => m.id);
      chosen.clear();
      for (const app of apps) chosen.add(app);
      // No guess for another device: a name in the list replaces its connection.
      name = kept ?? (forOther ? "" : deviceName());
      open = true;
    } catch (error) {
      refusal = explain(error);
    } finally {
      busy = false;
    }
  }

  async function create(): Promise<void> {
    busy = true;
    refusal = null;
    try {
      const { data } = await call<{
        url: string;
        qr_svg: string;
        expires_at: string;
      }>(ctx.api, "POST", "/me/device-setups", {
        body: {
          name: name.trim(),
          apps: apps.filter((app) => chosen.has(app)),
          ...(replaced.length > 0
            ? { replaces: replaced.map((p) => p.id) }
            : {}),
        },
        signal: ctx.signal,
      });
      // Still busy: a second link would end the one that is opening.
      if (open && !other) {
        leaveFor(data.url);
        return;
      }
      busy = false;
      if (open) showCode(data.qr_svg, data.expires_at);
    } catch (error) {
      busy = false;
      const problem = asProblem(error);
      refusal =
        problem.errors.map((e) => e.detail).join(" ") || explain(problem);
    }
  }

  function showCode(svg: string, until: string): void {
    code = { svg, until };
    expired = false;
    clearTimeout(expiry);
    // Shown for at least a minute, in case this computer's clock is ahead.
    const left = Math.max(Date.parse(until) - Date.now(), 60_000);
    expiry = setTimeout(() => {
      code = null;
      expired = true;
    }, left);
  }

  function forget(): void {
    clearTimeout(expiry);
    code = null;
    expired = false;
  }
  onDestroy(forget);

  /** The other device may be in the list by now; if it cannot be read, it stays as it was. */
  async function closed(): Promise<void> {
    if (!code && !expired) return;
    forget();
    try {
      passwords = await readPasswords();
    } catch {
      // The next visit reads it.
    }
  }

  /** Starts over when the browser brings back the page it left for the setup page. */
  function returned(event: PageTransitionEvent): void {
    if (event.persisted) open = busy = false;
  }
</script>

<svelte:window onpageshow={returned} />

{#snippet refused()}
  {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
{/snippet}

<p>
  Adds the calendars and the household’s contacts to the apps that are already
  on a device. You type no address and no password. Photos and Files have their
  own Stube apps.
</p>
{#if !here}
  <p>
    Set up a phone or tablet from here with a code. On a Mac, open this page
    there and choose <b>Set up this device</b>.
  </p>
{/if}
<div class="starts">
  {#if here}
    <Button
      variant="primary"
      loading={busy && !open && !other}
      disabled={busy}
      onclick={() => start(false)}
    >
      Set up this device
    </Button>
  {/if}
  <Button
    variant={here ? "secondary" : "primary"}
    loading={busy && !open && other}
    disabled={busy}
    onclick={() => start(true)}
  >
    Set up another device
  </Button>
</div>
{#if !open}{@render refused()}{/if}

<Dialog
  bind:open
  title={other ? "Set up another device" : "Set up this device"}
  description={other
    ? "The other device scans a code and shows the next steps."
    : android
      ? "The next page opens the app DAVx5 with everything filled in."
      : "The next page gives you a file for this device and shows how to install it."}
  locked={busy}
  onclose={closed}
>
  <div class="form">
    {#if code}
      <img
        src={`data:image/svg+xml,${encodeURIComponent(code.svg)}`}
        alt="QR code that sets up {name.trim()}"
      />
      <p>
        Scan this code with the camera of {name.trim()}. It works once, until {dateTime(
          ctx.session,
          code.until,
        )}. Do not show it to anyone else: it connects a device to your account.
      </p>
    {:else if expired}
      <p role="status">This code has expired.</p>
      {@render refused()}
    {:else}
      <p>
        {#if other}
          An iPhone or iPad must open the code in Safari. An Android phone needs
          the app DAVx5, so install that first.
        {:else if android}
          Android needs an extra app for this. Install the app DAVx5 first.
        {:else}
          Use Safari. Other browsers may not offer to install the file.
        {/if}
        If you added Calendar or Contacts to the device by hand before, remove those
        accounts from it first. Otherwise you see everything twice.
      </p>
      <TextField
        label="Device name"
        description="You see it in the list of connected phones."
        bind:value={name}
        required
      />
      <AppChoices {apps} {chosen} />
      {#if replaced[0]}
        <p role="status">
          {replaced[0].name} is already connected. This setup replaces that connection
          once the device uses it. For another device, enter another name.
        </p>
      {/if}
      {#if connected.length > replaced.length}
        <p role="status">
          A connection called {name.trim()} opens an app that you did not choose here,
          so it stays. You can disconnect it in the list of connected phones.
        </p>
      {/if}
      {@render refused()}
    {/if}
  </div>
  {#snippet actions()}
    {#if code}
      <Button variant="primary" onclick={() => (open = false)}>Done</Button>
    {:else}
      <Button
        disabled={busy}
        onclick={() => {
          open = false;
          refusal = null;
        }}
      >
        Cancel
      </Button>
      {#if expired}
        <Button
          variant="primary"
          loading={busy}
          onclick={() => start(true, name)}
        >
          Make a new code
        </Button>
      {:else}
        <Button
          variant="primary"
          loading={busy}
          disabled={name.trim() === "" || chosen.size === 0}
          onclick={create}
        >
          {#if other}
            {replaced.length > 0 ? "Replace and show code" : "Show code"}
          {:else}
            {replaced.length > 0 ? "Replace and continue" : "Continue"}
          {/if}
        </Button>
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
  }

  .form {
    display: grid;
    gap: var(--space-4);
  }

  .starts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  img {
    width: 100%;
    max-width: 16rem;
    margin-inline: auto;
  }

  .error {
    color: var(--danger);
  }
</style>
