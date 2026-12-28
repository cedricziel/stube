<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Dialog, Switch, TextField } from "@stube/ui";
  import {
    asProblem,
    call,
    copyText,
    discover,
    explain,
    formMessage,
    RetryKey,
  } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { IdentityProvider } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const PATH = "/admin/identity-providers";
  const FIELDS = [
    "/display_name",
    "/slug",
    "/issuer",
    "/client_id",
    "/client_secret",
  ];

  // Reading the list needs an admin sign-in, so it waits until it is asked for.
  let managing = $state(false);
  let providers: IdentityProvider[] = $state([]);
  let publicUrl = $state("");
  let failure: string | null = $state(null);

  let open = $state(false);
  /** The provider the form changes; null while adding one. */
  let editing = $state<IdentityProvider | null>(null);
  /** The provider whose removal waits for confirmation. */
  let confirming = $state<IdentityProvider | null>(null);
  let name = $state("");
  let slug = $state("");
  let issuer = $state("");
  let clientId = $state("");
  let secret = $state("");
  let busy = $state(false);
  let problem = $state<ProblemError | null>(null);
  const retry = new RetryKey();

  const general = $derived(formMessage(problem, FIELDS));
  const redirect = $derived(
    `${publicUrl}/login/federated/${editing?.slug ?? slug.trim()}/callback`,
  );
  const pathOf = (provider: IdentityProvider) =>
    `${PATH}/${encodeURIComponent(provider.id)}`;

  async function isInstanceAdmin(): Promise<boolean> {
    const { data } = await call<{ readonly instance_admin: boolean }>(
      ctx.api,
      "GET",
      "/me",
      { signal: ctx.signal },
    );
    return data.instance_admin;
  }

  async function load(): Promise<void> {
    const [{ data }, discovery] = await Promise.all([
      call<{ readonly items: readonly IdentityProvider[] }>(
        ctx.api,
        "GET",
        PATH,
        { signal: ctx.signal },
      ),
      discover(ctx.api, ctx.signal),
    ]);
    providers = [...data.items];
    publicUrl = (discovery.public_url ?? location.origin).replace(/\/$/, "");
  }

  function show(provider: IdentityProvider | null): void {
    editing = provider;
    name = provider?.display_name ?? "";
    slug = "";
    issuer = "";
    clientId = provider?.client_id ?? "";
    secret = "";
    problem = null;
    failure = null;
    open = true;
  }

  /** Sends every setting back; the server keeps a secret that is left out. */
  async function change(
    provider: IdentityProvider,
    settings: Partial<IdentityProvider> & { readonly client_secret?: string },
  ): Promise<void> {
    const { data } = await call<IdentityProvider>(
      ctx.api,
      "PUT",
      pathOf(provider),
      {
        body: {
          display_name: provider.display_name,
          client_id: provider.client_id,
          scopes: provider.scopes,
          enabled: provider.enabled,
          allow_account_creation: provider.allow_account_creation,
          trusted_for_auto_join: provider.trusted_for_auto_join,
          ...settings,
        },
        signal: ctx.signal,
      },
    );
    providers = providers.map((p) => (p.id === data.id ? data : p));
  }

  async function submit(work: () => Promise<string>): Promise<void> {
    if (busy) return;
    busy = true;
    problem = null;
    try {
      const done = await work();
      secret = "";
      open = false;
      ctx.toast(done);
    } catch (error) {
      problem = asProblem(error);
    } finally {
      busy = false;
    }
  }

  const save = (event: SubmitEvent): Promise<void> => {
    event.preventDefault();
    const provider = editing;
    const settings = {
      display_name: name.trim(),
      client_id: clientId.trim(),
      ...(secret ? { client_secret: secret } : {}),
    };
    return submit(async () => {
      if (provider) {
        await change(provider, settings);
        return "Provider saved.";
      }
      const body = { ...settings, slug: slug.trim(), issuer: issuer.trim() };
      try {
        const { data } = await call<IdentityProvider>(ctx.api, "POST", PATH, {
          body,
          idempotencyKey: retry.for(body),
          signal: ctx.signal,
        });
        providers = [...providers, data];
        retry.settle();
      } catch (error) {
        retry.settle(asProblem(error));
        throw error;
      }
      return `${body.display_name} added. Link your own account under Account security.`;
    });
  };

  async function remove(provider: IdentityProvider): Promise<void> {
    failure = null;
    try {
      await call(ctx.api, "DELETE", pathOf(provider), { signal: ctx.signal });
      providers = providers.filter((p) => p.id !== provider.id);
      ctx.toast(`${provider.display_name} was removed.`);
    } catch (error) {
      failure = explain(error);
    }
  }

  async function toggle(
    provider: IdentityProvider,
    enabled: boolean,
  ): Promise<void> {
    failure = null;
    try {
      await change(provider, { enabled });
    } catch (error) {
      failure = explain(error);
    }
  }
</script>

{#await isInstanceAdmin() then admin}
  {#if admin}
    <section>
      <h3 class="type-heading">Sign-in providers</h3>
      <p class="type-meta muted">
        People can sign in to this Stube with an account from another service,
        once they have linked it.
      </p>
      {#if !managing}
        <div>
          <Button onclick={() => (managing = true)}>
            Manage sign-in providers
          </Button>
        </div>
      {:else}
        <Loaded {load}>
          {#if failure}
            <p class="error" role="alert">{failure}</p>
          {/if}
          {#if providers.length === 0}
            <p class="type-meta">No providers yet.</p>
          {:else}
            <ul class="list" aria-label="Sign-in providers">
              {#each providers as provider (provider.id)}
                <li class="row">
                  <div class="text">
                    <span class="type-body-strong">
                      {provider.display_name}
                    </span>
                    <span class="type-meta muted">{provider.issuer}</span>
                  </div>
                  <Switch
                    label="Sign in with {provider.display_name}"
                    bind:checked={
                      () => provider.enabled,
                      (enabled) => void toggle(provider, enabled)
                    }
                  />
                  <Button
                    aria-label="Edit {provider.display_name}"
                    onclick={() => {
                      show(provider);
                    }}
                  >
                    Edit
                  </Button>
                </li>
              {/each}
            </ul>
          {/if}
          <div>
            <Button
              onclick={() => {
                show(null);
              }}
            >
              Add provider
            </Button>
          </div>
        </Loaded>
      {/if}
    </section>
  {/if}
{:catch}
  <!-- The parts below show the same failure. -->
{/await}

<Dialog
  bind:open
  title={editing ? `Edit ${editing.display_name}` : "Add a sign-in provider"}
  onclose={() => (secret = "")}
>
  <form class="form" id="identity-provider" onsubmit={save}>
    <TextField
      label="Name"
      description="Shown on the sign-in page, such as Kanidm."
      bind:value={name}
      pointer="/display_name"
      {problem}
      required
    />
    {#if !editing}
      <TextField
        label="Short name"
        description="Part of the redirect URL. It cannot change later."
        bind:value={slug}
        pointer="/slug"
        {problem}
        autocapitalize="none"
        spellcheck={false}
        required
      />
    {/if}
    {#if editing !== null || slug.trim() !== ""}
      <div class="redirect">
        <p class="type-meta muted">
          Register this redirect URL at the provider:
        </p>
        <code class="type-code">{redirect}</code>
        <div>
          <Button
            size="sm"
            onclick={() =>
              void copyText(ctx, redirect, {
                copied: "Redirect URL copied.",
                failed: "Select the redirect URL to copy it.",
              })}
          >
            Copy redirect URL
          </Button>
        </div>
      </div>
    {/if}
    {#if !editing}
      <TextField
        label="Issuer URL"
        type="url"
        description="The provider's OpenID Connect issuer."
        bind:value={issuer}
        pointer="/issuer"
        {problem}
        required
      />
    {/if}
    <TextField
      label="Client ID"
      bind:value={clientId}
      pointer="/client_id"
      {problem}
      autocapitalize="none"
      spellcheck={false}
      required
    />
    <TextField
      label="Client secret"
      type="password"
      autocomplete="off"
      description={editing?.has_client_secret
        ? "Leave empty to keep the current one."
        : "Stube stores it encrypted and never shows it again."}
      bind:value={secret}
      pointer="/client_secret"
      {problem}
    />
    {#if general}
      <p class="error" role="alert">{general}</p>
    {/if}
  </form>
  {#snippet actions()}
    {#if editing}
      {@const provider = editing}
      <Button
        variant="danger"
        disabled={busy}
        onclick={() => {
          open = false;
          confirming = provider;
        }}
      >
        Remove provider
      </Button>
    {/if}
    <Button
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button
      type="submit"
      form="identity-provider"
      variant="primary"
      loading={busy}
    >
      {editing ? "Save" : "Add provider"}
    </Button>
  {/snippet}
</Dialog>

<Dialog
  bind:open={
    () => confirming !== null,
    (open) => {
      if (!open) confirming = null;
    }
  }
  title="Remove {confirming?.display_name ?? ''}?"
  description="Nobody can sign in with it any more, and join rules that use it are removed too."
>
  {#snippet actions()}
    <Button
      onclick={() => {
        confirming = null;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      onclick={() => {
        const provider = confirming;
        confirming = null;
        if (provider) void remove(provider);
      }}
    >
      Remove provider
    </Button>
  {/snippet}
</Dialog>

<style>
  section {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-8);
  }

  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1;
    gap: var(--space-1);
    min-inline-size: 12rem;
    overflow-wrap: anywhere;
  }

  .form {
    display: grid;
    gap: var(--space-4);
  }

  .redirect {
    display: grid;
    gap: var(--space-2);
  }

  code {
    overflow-wrap: anywhere;
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
