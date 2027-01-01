<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select, Switch, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    apiClient,
    asProblem,
    copyText,
    discover,
    explain,
    RetryKey,
  } from "../api.ts";
  import { dateTime, scopeApps } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import AppChoices from "./AppChoices.svelte";
  import type { AccessToken, CreatedAccessToken } from "./api.ts";
  import { appNames } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();
  const named = $derived(appNames(ctx));

  /** The identity spec caps a token at 365 days and defaults to 90. */
  const EXPIRY = [
    { value: "30", label: t.tokens.days(30) },
    { value: "90", label: t.tokens.days(90) },
    { value: "180", label: t.tokens.days(180) },
    { value: "365", label: t.tokens.year },
  ] as const;

  let tokens: AccessToken[] = $state([]);
  let apps: readonly string[] = $state([]);
  let failure: string | null = $state(null);
  const revoking = new SvelteSet<string>();

  let open = $state(false);
  let name = $state("");
  const chosen = new SvelteSet<string>();
  let writes = $state(false);
  let days: (typeof EXPIRY)[number]["value"] = $state("90");
  let busy = $state(false);
  let refusal: string | null = $state(null);
  /** The new token, shown until the dialog closes and never again. */
  let created: CreatedAccessToken | null = $state(null);
  const retry = new RetryKey();

  /** `files:read files:write photos:read` → "Files (read and change), Photos (read only)". */
  const accessOf = (scopes: readonly string[]) =>
    scopeApps(scopes)
      .map((app) =>
        (scopes.includes(`${app}:write`)
          ? t.tokens.readAndChange
          : t.tokens.readOnly)(named(app)),
      )
      .join(", ");

  async function load(): Promise<void> {
    const [items, discovery] = await Promise.all([
      apiClient(ctx.api)
        .GET("/api/v1/me/tokens", { signal: ctx.signal })
        .then(({ data }) => data.items),
      discover(ctx.api, ctx.signal),
    ]);
    tokens = items;
    apps = (discovery.modules ?? []).map((m) => m.id);
  }

  function startCreate(): void {
    name = "";
    chosen.clear();
    writes = false;
    days = "90";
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
        .flatMap((app) =>
          writes ? [`${app}:read`, `${app}:write`] : [`${app}:read`],
        ),
      expires_in_days: Number(days),
    };
    try {
      const { data } = await apiClient(ctx.api).POST("/api/v1/me/tokens", {
        params: { header: { "Idempotency-Key": retry.for(body) } },
        body,
        signal: ctx.signal,
      });
      retry.settle();
      created = data;
      const { token: _secret, ...listed } = data;
      tokens = [...tokens, { ...listed, last_used_at: null }];
    } catch (error) {
      const problem = asProblem(error);
      retry.settle(problem);
      refusal = explain(problem);
    } finally {
      busy = false;
    }
  }

  async function revoke(token: AccessToken): Promise<void> {
    revoking.add(token.id);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/me/tokens/{id}", {
        params: { path: { id: token.id } },
        signal: ctx.signal,
      });
      tokens = tokens.filter((t) => t.id !== token.id);
      ctx.toast(t.tokens.revoked(token.name));
    } catch (error) {
      failure = explain(error);
    } finally {
      revoking.delete(token.id);
    }
  }

  const copy = (text: string) =>
    copyText(ctx, text, {
      copied: t.tokens.copied,
      failed: t.tokens.copyFailed,
    });
</script>

<section class="card" aria-labelledby="tokens-heading">
  <h3 id="tokens-heading" class="type-heading">{t.tokens.title}</h3>
  <p class="type-body muted">
    {t.tokens.intro}
  </p>
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label={t.tokens.title}>
      {#each tokens as token (token.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{token.name}</span>
            <span class="type-meta muted">
              {[
                accessOf(token.scopes),
                t.tokens.expires(dateTime(ctx.session, token.expires_at)),
                token.last_used_at
                  ? t.access.lastUsed(dateTime(ctx.session, token.last_used_at))
                  : t.access.neverUsed,
              ].join(" · ")}
            </span>
          </div>
          <Button
            aria-label={t.access.revokeOne(token.name)}
            disabled={revoking.has(token.id)}
            onclick={() => void revoke(token)}
          >
            {t.access.revoke}
          </Button>
        </li>
      {/each}
    </ul>
    {#if tokens.length === 0}
      <p class="type-body muted">{t.tokens.none}</p>
    {/if}
    <div>
      <Button onclick={startCreate}>{t.tokens.create}</Button>
    </div>
  </Loaded>
</section>

<Dialog
  bind:open
  title={created ? t.tokens.created(created.name) : t.tokens.create}
  description={created ? t.tokens.once : t.tokens.describe}
>
  {#if created}
    <p class="type-code secret">{created.token}</p>
    <p class="type-meta muted">
      {t.tokens.expiresAt(dateTime(ctx.session, created.expires_at))}
    </p>
  {:else}
    <div class="form">
      <TextField label={t.tokens.name} bind:value={name} required />
      <AppChoices {named} {apps} {chosen} />
      <Switch label={t.tokens.allowChanges} bind:checked={writes} />
      <Select
        label={t.tokens.expiresAfter}
        options={EXPIRY}
        bind:value={days}
      />
      {#if refusal}
        <p class="error" role="alert">{refusal}</p>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    {#if created}
      {const token = $derived(created.token)}
      <Button onclick={() => void copy(token)}>{t.tokens.copy}</Button>
      <Button
        variant="primary"
        onclick={() => {
          open = false;
          created = null;
        }}
      >
        {t.common.done}
      </Button>
    {:else}
      <Button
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

  .secret {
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
