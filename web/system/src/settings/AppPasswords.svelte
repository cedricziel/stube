<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    asProblem,
    call,
    copyText,
    discover,
    explain,
    isStoredRefusal,
    listAll,
  } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { AppPassword, CreatedAppPassword, Me } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let passwords: AppPassword[] = $state([]);
  /** Apps that serve a client protocol under `/dav/`, the only place app passwords work. */
  let apps: readonly string[] = $state([]);
  let publicUrl = $state("");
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
  /** Kept until the password is created, so trying again cannot create two. */
  let key = crypto.randomUUID();
  /** The request body `key` belongs to; a different password is a new request. */
  let keyFor = "";

  /** The apps the new password may use, each with its server URL. */
  const granted = $derived(
    created
      ? apps.filter((app) => created?.scopes.includes(`${app}:read`))
      : [],
  );

  const label = (app: string) => app.charAt(0).toUpperCase() + app.slice(1);
  /** `music:read music:write` → "Music". */
  const appsOf = (scopes: readonly string[]) =>
    [...new Set(scopes.map((s) => s.split(":")[0] ?? s))].map(label).join(", ");
  const serverUrl = (app: string) =>
    `${publicUrl}/dav/${encodeURIComponent(app)}`;

  async function load(): Promise<void> {
    const [items, discovery, me] = await Promise.all([
      listAll<AppPassword>(ctx.api, "/me/app-passwords", ctx.signal),
      discover(ctx.api, ctx.signal),
      call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal }),
    ]);
    passwords = items;
    apps = (discovery.modules ?? [])
      .filter((m) => m.protocols.length > 0)
      .map((m) => m.id);
    publicUrl = (discovery.public_url ?? location.origin).replace(/\/+$/, "");
    username = me.data.username;
  }

  function startCreate(): void {
    name = "";
    chosen.clear();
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
    const sent = JSON.stringify(body);
    if (keyFor !== sent) {
      key = crypto.randomUUID();
      keyFor = sent;
    }
    try {
      const { data } = await call<CreatedAppPassword>(
        ctx.api,
        "POST",
        "/me/app-passwords",
        { body, idempotencyKey: key, signal: ctx.signal },
      );
      keyFor = "";
      created = data;
      const { password: _secret, ...listed } = data;
      passwords = [...passwords, listed];
    } catch (error) {
      const problem = asProblem(error);
      if (isStoredRefusal(problem)) keyFor = "";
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

<h2 class="type-title">App passwords and tokens</h2>
<section aria-labelledby="app-passwords-heading">
  <h3 id="app-passwords-heading" class="type-heading">App passwords</h3>
  <p class="type-meta muted">
    Apps that cannot sign in with a passkey, such as a music or calendar app,
    use an app password. Create one per device, so you can revoke it alone.
  </p>
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label="App passwords">
      {#each passwords as password (password.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{password.name}</span>
            <span class="type-meta muted">
              {[
                appsOf(password.scopes),
                `created ${dateTime(ctx.session, password.created_at)}`,
                password.last_used_at
                  ? `last used ${dateTime(ctx.session, password.last_used_at)}`
                  : "Never used",
              ].join(" · ")}
            </span>
          </div>
          <Button
            aria-label="Revoke {password.name}"
            disabled={revoking.has(password.id)}
            onclick={() => void revoke(password)}
          >
            Revoke
          </Button>
        </li>
      {/each}
    </ul>
    {#if passwords.length === 0}
      <p class="type-meta">No app passwords yet.</p>
    {/if}
    <div>
      {#if apps.length > 0}
        <Button onclick={startCreate}>Create app password</Button>
      {:else}
        <p class="type-meta">No app here needs an app password.</p>
      {/if}
    </div>
  </Loaded>
</section>

<Dialog
  bind:open
  title={created ? `App password for ${created.name}` : "Create app password"}
  description={created
    ? "Shown only now. Enter it in the app together with your user name."
    : "Name the device and choose the apps it may use."}
>
  {#if created}
    <dl class="secret">
      <dt class="type-meta muted">User name</dt>
      <dd class="type-code">{username}</dd>
      <dt class="type-meta muted">Password</dt>
      <dd class="type-code">{created.password}</dd>
      {#each granted as app (app)}
        <dt class="type-meta muted">{label(app)} server</dt>
        <dd class="type-code">{serverUrl(app)}</dd>
      {/each}
    </dl>
  {:else}
    <TextField label="Device name" bind:value={name} required />
    <fieldset>
      <legend class="type-meta">Apps</legend>
      {#each apps as app (app)}
        <Checkbox
          label={label(app)}
          checked={chosen.has(app)}
          onchange={(on) => {
            if (on) chosen.add(app);
            else chosen.delete(app);
          }}
        />
      {/each}
    </fieldset>
    {#if refusal}
      <p class="error" role="alert">{refusal}</p>
    {/if}
  {/if}
  {#snippet actions()}
    {#if created}
      {@const password = created.password}
      <Button onclick={() => void copy(password)}>Copy password</Button>
      <Button
        variant="primary"
        onclick={() => {
          open = false;
          created = null;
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

  fieldset {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-block-end: var(--space-2);
    padding: 0;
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

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
