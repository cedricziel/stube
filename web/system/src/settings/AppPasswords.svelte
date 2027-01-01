<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    apiClient,
    asProblem,
    copyText,
    discover,
    type Discovery,
    explain,
    isStoredRefusal,
    readDiscovery,
    RetryKey,
  } from "../api.ts";
  import { dateTime, scopeApps } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword, CreatedAppPassword } from "./api.ts";
  import DeviceSetup from "./DeviceSetup.svelte";
  import { type PhoneApp, serverUrl, unusable } from "./phone.ts";
  import PhoneSetup from "./PhoneSetup.svelte";
  import { appNames } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  /** How long a creation without an answer keeps its dialog open. */
  const ANSWER_MS = 30_000;

  let {
    ctx,
    phone,
  }: {
    ctx: ModuleContext;
    /** Connects a phone to this one app instead of managing every app password. */
    phone?: PhoneApp;
  } = $props();
  const named = $derived(appNames(ctx));

  const words = $derived(
    phone
      ? {
          list: t.phone.list,
          empty: t.phone.none,
          revoke: t.phone.disconnect,
          revokeOne: t.phone.disconnectOne,
          once: t.phone.once,
          describe: t.phone.describe,
        }
      : {
          list: t.appPasswords.title,
          empty: t.appPasswords.none,
          revoke: t.access.revoke,
          revokeOne: t.access.revokeOne,
          once: t.appPasswords.once,
          describe: t.appPasswords.describe,
        },
  );

  let passwords: AppPassword[] = $state([]);
  /** Apps that serve a client protocol under `/dav/`, the only place app passwords work. */
  let apps: readonly string[] = $state([]);
  let discovery: Partial<Discovery> = $state({});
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
  /** The creation the open dialog waits for. */
  let request: AbortController | null = null;
  /** It took too long, so the person may close the dialog. */
  let slow = $state(false);
  /** The name of a password that may exist although nobody saw its value. */
  let unseen: string | null = $state(null);
  /** Changes with the list, so an older answer never replaces a newer one. */
  let version = 0;
  /** The phone whose disconnection waits for confirmation. */
  let confirming: AppPassword | null = $state(null);

  /** The apps the new password may use, each with its server URL. */
  const granted = $derived(
    created
      ? apps.filter((app) => created?.scopes.includes(`${app}:read`))
      : [],
  );

  /** `music:read music:write` → "Music". */
  const appsOf = (scopes: readonly string[]) =>
    scopeApps(scopes).map(named).join(", ");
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

  /** The other apps a phone's password opens, which a disconnect cuts off too. */
  const others = (password: AppPassword) =>
    appsOf(password.scopes.filter((s) => !s.startsWith(`${phone?.id ?? ""}:`)));

  async function load(): Promise<void> {
    const [items, found, me] = await Promise.all([
      apiClient(ctx.api)
        .GET("/api/v1/me/app-passwords", { signal: ctx.signal })
        .then(({ data }) => data.items),
      (phone ? readDiscovery : discover)(ctx.api, ctx.signal),
      apiClient(ctx.api).GET("/api/v1/me", { signal: ctx.signal }),
    ]);
    passwords = items;
    discovery = found;
    apps = (found.modules ?? [])
      .filter((m) => (m.protocols ?? []).length > 0)
      .map((m) => m.id);
    username = me.data.username;
  }

  /** Says that `name` may have a password nobody saw, and lists it if the server has it. */
  async function lost(name: string): Promise<void> {
    unseen = name;
    const now = ++version;
    try {
      const items = (
        await apiClient(ctx.api).GET("/api/v1/me/app-passwords", {
          signal: ctx.signal,
        })
      ).data.items;
      if (now === version) passwords = items;
    } catch {
      // The notice stays; the list is as old as before.
    }
  }

  function closed(): void {
    created = null;
    if (!request) return;
    request.abort();
    request = null;
    busy = false;
    void lost(name.trim());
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
    slow = false;
    refusal = null;
    const sent = (request = new AbortController());
    const timer = setTimeout(() => {
      if (request === sent) slow = true;
    }, ANSWER_MS);
    const body = {
      name: name.trim(),
      scopes: apps
        .filter((app) => chosen.has(app))
        .flatMap((app) => [`${app}:read`, `${app}:write`]),
    };
    try {
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/me/app-passwords",
        {
          params: { header: { "Idempotency-Key": retry.for(body) } },
          body,
          signal: AbortSignal.any([ctx.signal, sent.signal]),
        },
      );
      // Closed in the meantime: nobody saw this value.
      if (request !== sent) {
        void lost(body.name);
        return;
      }
      retry.settle();
      version++;
      if (unseen === data.name) unseen = null;
      created = data;
      const { password: _secret, ...listed } = data;
      // A repeated creation may already be in the list.
      passwords = [...passwords.filter((p) => p.id !== listed.id), listed];
    } catch (error) {
      if (request !== sent) return;
      const problem = asProblem(error);
      retry.settle(problem);
      refusal = explain(problem);
      if (!isStoredRefusal(problem)) void lost(body.name);
    } finally {
      clearTimeout(timer);
      if (request === sent) {
        request = null;
        busy = false;
      }
    }
  }

  async function revoke(password: AppPassword): Promise<void> {
    revoking.add(password.id);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/me/app-passwords/{id}", {
        params: { path: { id: password.id } },
        signal: ctx.signal,
      });
      version++;
      passwords = passwords.filter((p) => p.id !== password.id);
      // A repeated creation would show the value of the password that is gone.
      retry.settle();
      if (unseen === password.name) unseen = null;
      ctx.toast(t.appPasswords.revoked(password.name));
    } catch (error) {
      failure = explain(error);
    } finally {
      revoking.delete(password.id);
    }
  }

  const copy = (text: string) =>
    copyText(ctx, text, {
      copied: t.appPasswords.copied,
      failed: t.appPasswords.copyFailed,
    });
</script>

{#snippet creation()}
  <div>
    {#if apps.length > 0}
      <Button onclick={startCreate}>{t.appPasswords.create}</Button>
    {:else}
      <p class="type-body muted">{t.appPasswords.notNeeded}</p>
    {/if}
  </div>
{/snippet}

<section class={{ card: !phone }} aria-labelledby="app-passwords-heading">
  {#if phone}
    <h2 id="app-passwords-heading" class="type-title">
      {t.phone.title(named(phone.id))}
    </h2>
  {:else}
    <h3 id="app-passwords-heading" class="type-heading">
      {t.appPasswords.title}
    </h3>
    <p class="type-body muted">
      {t.appPasswords.intro}
    </p>
  {/if}
  <Loaded {load}>
    {#if phone}
      {#if !unusable(serverUrl(discovery, phone.id))}
        <DeviceSetup {ctx} bind:passwords />
      {/if}
      <h3 class="type-heading">{t.phone.byHand}</h3>
      <p>
        {t.phone.byHandAdvice}
      </p>
      {@render creation()}
      <PhoneSetup
        {ctx}
        {phone}
        {username}
        server={serverUrl(discovery, phone.id)}
      />
      <h3 class="type-heading">{t.phone.list}</h3>
    {/if}
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    {#if unseen !== null}
      <p role="alert">
        {t.appPasswords.unconfirmed(unseen, words.revoke)}
      </p>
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
                      t.appPasswords.createdAt(
                        dateTime(ctx.session, password.created_at),
                      ),
                    ]),
                ...(phone && others(password)
                  ? [t.phone.alsoOpens(others(password))]
                  : []),
                password.last_used_at
                  ? (phone ? t.phone : t.access).lastUsed(
                      dateTime(ctx.session, password.last_used_at),
                    )
                  : t.access.neverUsed,
              ].join(" · ")}
            </span>
          </div>
          <Button
            aria-label={words.revokeOne(password.name)}
            disabled={revoking.has(password.id)}
            onclick={() => {
              if (phone) confirming = password;
              else void revoke(password);
            }}
          >
            {words.revoke}
          </Button>
        </li>
      {/each}
    </ul>
    {#if shown.length === 0}
      <p class="type-body muted">{words.empty}</p>
    {/if}
    {#if !phone}{@render creation()}{/if}
  </Loaded>
</section>

<Dialog
  bind:open
  title={created ? t.appPasswords.created(created.name) : t.appPasswords.create}
  description={created ? words.once : words.describe}
  locked={busy && !slow}
  onclose={closed}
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
      <dt class="type-meta muted">{t.appPasswords.username}</dt>
      <dd class="type-code">{username}</dd>
      <dt class="type-meta muted">{t.appPasswords.password}</dt>
      <dd class="type-code">{created.password}</dd>
      {#each granted as app (app)}
        <dt class="type-meta muted">{t.appPasswords.server(named(app))}</dt>
        <dd class="type-code">{serverUrl(discovery, app)}</dd>
      {/each}
    </dl>
  {:else}
    <div class="form">
      <TextField label={t.appPasswords.deviceName} bind:value={name} required />
      {#if !phone}<AppChoices {named} {apps} {chosen} />{/if}
      {#if refusal}
        <p class="error" role="alert">{refusal}</p>
      {/if}
      {#if busy && slow}
        <p role="status">
          {t.appPasswords.slow}
        </p>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    {#if created}
      {const password = $derived(created.password)}
      <Button onclick={() => void copy(password)}>{t.appPasswords.copy}</Button>
      <Button
        variant="primary"
        onclick={() => {
          open = false;
        }}
      >
        {t.common.done}
      </Button>
    {:else}
      <Button
        disabled={busy && !slow}
        onclick={() => {
          open = false;
        }}
      >
        {t.common.cancel}
      </Button>
      <Button
        variant="primary"
        loading={busy}
        disabled={name.trim() === "" || chosen.size === 0}
        onclick={() => void create()}
      >
        {t.common.create}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<Dialog
  bind:open={
    () => confirming !== null,
    (open) => {
      if (!open) confirming = null;
    }
  }
  title={t.phone.disconnectQuestion(confirming?.name ?? "")}
  description={[
    t.phone.disconnectEffect,
    ...(confirming && others(confirming)
      ? [t.phone.disconnectAlso(others(confirming))]
      : []),
  ].join(" ")}
>
  {#snippet actions()}
    <Button
      onclick={() => {
        confirming = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button
      variant="danger"
      onclick={() => {
        const password = confirming;
        confirming = null;
        if (password) void revoke(password);
      }}
    >
      {t.phone.disconnect}
    </Button>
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
