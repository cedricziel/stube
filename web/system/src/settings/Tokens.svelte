<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select, Switch, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    asProblem,
    call,
    copyText,
    discover,
    explain,
    listAll,
    RetryKey,
  } from "../api.ts";
  import { appName, dateTime, scopeApps } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import AppChoices from "./AppChoices.svelte";
  import type { AccessToken, CreatedAccessToken } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** The identity spec caps a token at 365 days and defaults to 90. */
  const EXPIRY = [
    { value: "30", label: "30 days" },
    { value: "90", label: "90 days" },
    { value: "180", label: "180 days" },
    { value: "365", label: "1 year" },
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
      .map(
        (app) =>
          `${appName(app)} (${scopes.includes(`${app}:write`) ? "read and change" : "read only"})`,
      )
      .join(", ");

  async function load(): Promise<void> {
    const [items, discovery] = await Promise.all([
      listAll<AccessToken>(ctx.api, "/me/tokens", ctx.signal),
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
      const { data } = await call<CreatedAccessToken>(
        ctx.api,
        "POST",
        "/me/tokens",
        { body, idempotencyKey: retry.for(body), signal: ctx.signal },
      );
      retry.settle();
      created = data;
      const { token: _secret, ...listed } = data;
      tokens = [...tokens, listed];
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
      await call(
        ctx.api,
        "DELETE",
        `/me/tokens/${encodeURIComponent(token.id)}`,
        { signal: ctx.signal },
      );
      tokens = tokens.filter((t) => t.id !== token.id);
      ctx.toast(`${token.name} no longer works.`);
    } catch (error) {
      failure = explain(error);
    } finally {
      revoking.delete(token.id);
    }
  }

  const copy = (text: string) =>
    copyText(ctx, text, {
      copied: "Token copied.",
      failed: "The token could not be copied. Select it and copy it.",
    });
</script>

<section class="card" aria-labelledby="tokens-heading">
  <h3 id="tokens-heading" class="type-heading">Access tokens</h3>
  <p class="type-meta muted">
    Scripts and tools use a token to call the Stube API as you, in this
    household. A token expires; revoke it as soon as you no longer need it.
  </p>
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label="Access tokens">
      {#each tokens as token (token.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{token.name}</span>
            <span class="type-meta muted">
              {[
                accessOf(token.scopes),
                `expires ${dateTime(ctx.session, token.expires_at)}`,
                token.last_used_at
                  ? `last used ${dateTime(ctx.session, token.last_used_at)}`
                  : "Never used",
              ].join(" · ")}
            </span>
          </div>
          <Button
            aria-label="Revoke {token.name}"
            disabled={revoking.has(token.id)}
            onclick={() => void revoke(token)}
          >
            Revoke
          </Button>
        </li>
      {/each}
    </ul>
    {#if tokens.length === 0}
      <p class="type-meta">No tokens yet.</p>
    {/if}
    <div>
      <Button onclick={startCreate}>Create token</Button>
    </div>
  </Loaded>
</section>

<Dialog
  bind:open
  title={created ? `Token ${created.name}` : "Create token"}
  description={created
    ? "Shown only now. Store it where the script or tool reads it."
    : "Name the token and choose what it may do."}
>
  {#if created}
    <p class="type-code secret">{created.token}</p>
    <p class="type-meta muted">
      Expires {dateTime(ctx.session, created.expires_at)}.
    </p>
  {:else}
    <div class="form">
      <TextField label="Name" bind:value={name} required />
      <AppChoices {apps} {chosen} />
      <Switch label="Allow changes" bind:checked={writes} />
      <Select label="Expires after" options={EXPIRY} bind:value={days} />
      {#if refusal}
        <p class="error" role="alert">{refusal}</p>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    {#if created}
      {@const token = created.token}
      <Button onclick={() => void copy(token)}>Copy token</Button>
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
