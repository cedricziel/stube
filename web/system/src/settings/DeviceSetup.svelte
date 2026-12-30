<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { apiClient, asProblem, explain } from "../api.ts";
  import { dateTime, scopeApps } from "../format.ts";
  import { appNames } from "./appearance.ts";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword } from "./api.ts";
  import { leaveFor } from "./leave.ts";
  import { canSetUp, deviceName, phoneAccount, thisDevice } from "./phone.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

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
    apiClient(ctx.api)
      .GET("/api/v1/me/app-passwords", { signal: ctx.signal })
      .then(({ data }) => data.items);

  async function start(forOther: boolean, kept?: string): Promise<void> {
    other = forOther;
    forget();
    busy = true;
    refusal = null;
    try {
      const [modules, own] = await Promise.all([
        apiClient(ctx.api)
          .GET("/api/v1/household/modules", { signal: ctx.signal })
          .then(({ data }) => data.items),
        readPasswords(),
      ]);
      passwords = own;
      apps = modules
        .filter((m) => m.enabled && phoneAccount(m.protocols))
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
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/me/device-setups",
        {
          body: {
            name: name.trim(),
            apps: apps.filter((app) => chosen.has(app)),
            ...(replaced.length > 0
              ? { replaces: replaced.map((p) => p.id) }
              : {}),
          },
          signal: ctx.signal,
        },
      );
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
  {t.deviceSetup.intro}
</p>
{#if !here}
  <p>
    {t.deviceSetup.fromHere} <b>{t.deviceSetup.here}</b>.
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
      {t.deviceSetup.here}
    </Button>
  {/if}
  <Button
    variant={here ? "secondary" : "primary"}
    loading={busy && !open && other}
    disabled={busy}
    onclick={() => start(true)}
  >
    {t.deviceSetup.other}
  </Button>
</div>
{#if !open}{@render refused()}{/if}

<Dialog
  bind:open
  title={other ? t.deviceSetup.other : t.deviceSetup.here}
  description={other
    ? t.deviceSetup.otherAdvice
    : android
      ? t.deviceSetup.androidAdvice
      : t.deviceSetup.fileAdvice}
  locked={busy}
  onclose={closed}
>
  <div class="form">
    {#if code}
      <img
        src={`data:image/svg+xml,${encodeURIComponent(code.svg)}`}
        alt={t.deviceSetup.codeOf(name.trim())}
      />
      <p>
        {t.deviceSetup.scan(name.trim(), dateTime(ctx.session, code.until))}
      </p>
    {:else if expired}
      <p role="status">{t.deviceSetup.expired}</p>
      {@render refused()}
    {:else}
      <p>
        {#if other}
          {t.deviceSetup.beforeOther}
        {:else if android}
          {t.deviceSetup.beforeAndroid}
        {:else}
          {t.deviceSetup.beforeFile}
        {/if}
        {t.deviceSetup.removeOld}
      </p>
      <TextField
        label={t.appPasswords.deviceName}
        description={t.deviceSetup.nameAdvice}
        bind:value={name}
        required
      />
      <AppChoices named={appNames(ctx)} {apps} {chosen} />
      {#if chosen.size < apps.length && (other || !android)}
        <p role="status">
          {other ? t.deviceSetup.leftOutOther : t.deviceSetup.leftOut}
        </p>
      {/if}
      {#if replaced[0]}
        <p role="status">
          {t.deviceSetup.replaces(replaced[0].name)}
        </p>
      {/if}
      {#if connected.length > replaced.length}
        <p role="status">
          {t.deviceSetup.keeps(name.trim())}
        </p>
      {/if}
      {@render refused()}
    {/if}
  </div>
  {#snippet actions()}
    {#if code}
      <Button variant="primary" onclick={() => (open = false)}>
        {t.common.done}
      </Button>
    {:else}
      <Button
        disabled={busy}
        onclick={() => {
          open = false;
          refusal = null;
        }}
      >
        {t.common.cancel}
      </Button>
      {#if expired}
        <Button
          variant="primary"
          loading={busy}
          onclick={() => start(true, name)}
        >
          {t.deviceSetup.newCode}
        </Button>
      {:else}
        <Button
          variant="primary"
          loading={busy}
          disabled={name.trim() === "" || chosen.size === 0}
          onclick={create}
        >
          {#if other}
            {replaced.length > 0
              ? t.deviceSetup.replaceAndShow
              : t.deviceSetup.showCode}
          {:else}
            {replaced.length > 0
              ? t.deviceSetup.replaceAndContinue
              : t.deviceSetup.continue}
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
