<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    asProblem,
    call,
    copyText,
    discover,
    explain,
    type Discovery,
    RetryKey,
    listAll,
  } from "../api.ts";
  import { appName, dateTime, scopeApps } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword, CreatedAppPassword, Me } from "./api.ts";
  import { type PhoneApp, serverUrl } from "./phone.ts";
  import PhoneSetup from "./PhoneSetup.svelte";

  let {
    ctx,
    phone,
  }: {
    ctx: ModuleContext;
    /** Connects a phone to this one app instead of managing every app password. */
    phone?: PhoneApp;
  } = $props();

  const words = $derived(
    phone
      ? {
          list: "Connected phones",
          empty: "No phone connected yet.",
          revoke: "Disconnect",
          once: "Shown only now. Enter it on the phone with the other values.",
          describe: "Name the phone, so you can disconnect it alone.",
        }
      : {
          list: "App passwords",
          empty: "No app passwords yet.",
          revoke: "Revoke",
          once: "Shown only now. Enter it in the app together with your user name.",
          describe: "Name the device and choose the apps it may use.",
        },
  );

  let passwords: AppPassword[] = $state([]);
  /** Apps that serve a client protocol under `/dav/`, the only place app passwords work. */
  let apps: readonly string[] = $state([]);
  let discovery: Discovery = $state({});
  let username = $state("");
  let failure: string | null = $state(null);
  const revoking = new SvelteSet<string>();

  let open = $state(false);
  let name = $state("");
  const chosen = new SvelteSet<string>();
  let busy = $state(false);
  let refusal: string | null = $state(null);
  /** The new password, shown until the dialog closes and never again. */
  let created: CreatedAppPassword | null = $state(null);
  const retry = new RetryKey();

  /** The apps the new password may use, each with its server URL. */
  const granted = $derived(
    created
      ? apps.filter((app) => created?.scopes.includes(`${app}:read`))
      : [],
  );

  /** `music:read music:write` → "Music". */
  const appsOf = (scopes: readonly string[]) =>
    scopeApps(scopes).map(appName).join(", ");
  /** A password of another household opens another household's data. */
  const shown = $derived(
    phone
      ? passwords.filter(
          (p) =>
            p.household_id === ctx.session.householdId &&
            p.scopes.includes(`${phone.id}:read`),
        )
      : passwords,
  );

  async function load(): Promise<void> {
    const [items, found, me] = await Promise.all([
      listAll<AppPassword>(ctx.api, "/me/app-passwords", ctx.signal),
      discover(ctx.api, ctx.signal),
      call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal }),
    ]);
    passwords = items;
    discovery = found;
    apps = (found.modules ?? [])
      .filter((m) => m.protocols.length > 0)
      .map((m) => m.id);
    username = me.data.username;
  }

  function startCreate(): void {
    name = "";
    chosen.clear();
    if (phone) chosen.add(phone.id);
    refusal = null;
    created = null;
    open = true;
  }

  async function create(): Promise<void> {
    if (busy) return;
    busy = true;
    refusal = null;
    const body = {
      name: name.trim(),
      scopes: apps
        .filter((app) => chosen.has(app))
        .flatMap((app) => [`${app}:read`, `${app}:write`]),
    };
    try {
      const { data } = await call<CreatedAppPassword>(
        ctx.api,
        "POST",
        "/me/app-passwords",
        { body, idempotencyKey: retry.for(body), signal: ctx.signal },
      );
      retry.settle();
      created = data;
      const { password: _secret, ...listed } = data;
      passwords = [...passwords, listed];
    } catch (error) {
      const problem = asProblem(error);
      retry.settle(problem);
      refusal = explain(problem);
    } finally {
      busy = false;
    }
  }

  async function revoke(password: AppPassword): Promise<void> {
    revoking.add(password.id);
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/me/app-passwords/${encodeURIComponent(password.id)}`,
        { signal: ctx.signal },
      );
      passwords = passwords.filter((p) => p.id !== password.id);
      ctx.toast(`${password.name} can no longer sign in.`);
    } catch (error) {
      failure = explain(error);
    } finally {
      revoking.delete(password.id);
    }
  }

  const copy = (text: string) =>
    copyText(ctx, text, {
      copied: "Password copied.",
      failed: "The password could not be copied. Select it and copy it.",
    });
</script>

{#snippet creation()}
  <div>
    {#if apps.length > 0}
      <Button variant={phone ? "primary" : "secondary"} onclick={startCreate}>
        Create app password
      </Button>
    {:else}
      <p class="type-meta">No app here needs an app password.</p>
    {/if}
  </div>
{/snippet}

<section aria-labelledby="app-passwords-heading">
  {#if phone}
    <h2 id="app-passwords-heading" class="type-title">
      Connect a phone to {appName(phone.id)}
    </h2>
    <p>
      Create an app password for the phone. Then enter it there with these
      values.
    </p>
  {:else}
    <h3 id="app-passwords-heading" class="type-heading">App passwords</h3>
    <p class="type-meta muted">
      Apps that cannot sign in with a passkey, such as a music or calendar app,
      use an app password. Create one per device, so you can revoke it alone.
    </p>
  {/if}
  <Loaded {load}>
    {#if phone}
      {@render creation()}
      <PhoneSetup
        {ctx}
        {phone}
        {username}
        server={serverUrl(discovery, phone.id)}
      />
      <h3 class="type-heading">Connected phones</h3>
    {/if}
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label={words.list}>
      {#each shown as password (password.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{password.name}</span>
            <span class="type-meta muted">
              {[
                ...(phone
                  ? []
                  : [
                      appsOf(password.scopes),
                      `created ${dateTime(ctx.session, password.created_at)}`,
                    ]),
                password.last_used_at
                  ? `${phone ? "Last" : "last"} used ${dateTime(ctx.session, password.last_used_at)}`
                  : "Never used",
              ].join(" · ")}
            </span>
          </div>
          <Button
            aria-label="{words.revoke} {password.name}"
            disabled={revoking.has(password.id)}
            onclick={() => void revoke(password)}
          >
            {words.revoke}
          </Button>
        </li>
      {/each}
    </ul>
    {#if shown.length === 0}
      <p class="type-meta">{words.empty}</p>
    {/if}
    {#if !phone}{@render creation()}{/if}
  </Loaded>
</section>

<Dialog
  bind:open
  title={created ? `App password for ${created.name}` : "Create app password"}
  description={created ? words.once : words.describe}
  onclose={() => {
    created = null;
  }}
>
  {#if created && phone}
    <PhoneSetup
      {ctx}
      {phone}
      {username}
      server={serverUrl(discovery, phone.id)}
      password={created.password}
    />
  {:else if created}
    <dl class="secret">
      <dt class="type-meta muted">User name</dt>
      <dd class="type-code">{username}</dd>
      <dt class="type-meta muted">Password</dt>
      <dd class="type-code">{created.password}</dd>
      {#each granted as app (app)}
        <dt class="type-meta muted">{appName(app)} server</dt>
        <dd class="type-code">{serverUrl(discovery, app)}</dd>
      {/each}
    </dl>
  {:else}
    <div class="form">
      <TextField label="Device name" bind:value={name} required />
      {#if !phone}<AppChoices {apps} {chosen} />{/if}
      {#if refusal}
        <p class="error" role="alert">{refusal}</p>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    {#if created}
      {@const password = created.password}
      <Button onclick={() => void copy(password)}>Copy password</Button>
      <Button
        variant="primary"
        onclick={() => {
          open = false;
        }}
      >
        Done
      </Button>
    {:else}
      <Button
        onclick={() => {
          open = false;
        }}
      >
        Cancel
      </Button>
      <Button
        variant="primary"
        loading={busy}
        disabled={name.trim() === "" || chosen.size === 0}
        onclick={() => void create()}
      >
        Create
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1;
    gap: var(--space-1);
  }

  .secret {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-4);
    margin: 0;
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .form {
    display: grid;
    gap: var(--space-4);
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
