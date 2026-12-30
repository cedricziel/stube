<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Select, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import {
    apiClient,
    asProblem,
    explain,
    formMessage,
    RetryKey,
  } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { JoinRule, TrustedProvider } from "./api.ts";
  import { roleName } from "./roles.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  const MATCHES = [
    { value: "email_domain", label: t.joinRules.emailDomain },
    { value: "claim", label: t.joinRules.claim },
  ] as const;
  const ROLES = (["member", "guest"] as const).map((value) => ({
    value,
    label: t.roles[value],
  }));

  let rules: JoinRule[] = $state([]);
  let providers: readonly TrustedProvider[] = $state([]);
  let providerId = $state("");
  let matchKind = $state<JoinRule["match_kind"]>("email_domain");
  let claim = $state("");
  let value = $state("");
  let role = $state<JoinRule["role"]>("member");
  let adding = $state(false);
  let problem = $state<ProblemError | null>(null);
  let failure: string | null = $state(null);
  const removing = new SvelteSet<string>();
  const retry = new RetryKey();

  /** The pointers whose errors a field shows; others go to the form's message. */
  const fields = $derived(
    matchKind === "claim" ? ["/claim", "/value"] : ["/value"],
  );

  const providerOptions = $derived(
    providers.map((p) => ({ value: p.id, label: p.display_name })),
  );
  /** The problem's title, unless a field shows one of its errors. */
  const general = $derived(formMessage(problem, fields));

  const providerName = (id: string) =>
    providers.find((p) => p.id === id)?.display_name ?? id;
  const describeMatch = (rule: JoinRule) =>
    rule.match_kind === "email_domain"
      ? t.joinRules.emailAt(rule.value)
      : t.joinRules.claimIs(rule.claim, rule.value);

  async function load(): Promise<void> {
    const { data } = await apiClient(ctx.api).GET(
      "/api/v1/household/join-rules",
      { signal: ctx.signal },
    );
    rules = [...data.items];
    providers = data.providers;
    providerId = providers[0]?.id ?? "";
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (adding) return;
    adding = true;
    problem = null;
    failure = null;
    const body = {
      provider_id: providerId,
      match_kind: matchKind,
      ...(matchKind === "claim" ? { claim: claim.trim() } : {}),
      value: value.trim(),
      role,
    };
    try {
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/household/join-rules",
        {
          params: { header: { "Idempotency-Key": retry.for(body) } },
          body,
          signal: ctx.signal,
        },
      );
      retry.settle();
      rules = [...rules, data];
      claim = "";
      value = "";
      ctx.toast(t.joinRules.added);
    } catch (error) {
      problem = asProblem(error);
      retry.settle(problem);
    } finally {
      adding = false;
    }
  }

  async function remove(rule: JoinRule): Promise<void> {
    removing.add(rule.id);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/household/join-rules/{id}", {
        params: { path: { id: rule.id } },
        signal: ctx.signal,
      });
      rules = rules.filter((r) => r.id !== rule.id);
      ctx.toast(t.joinRules.removed);
    } catch (error) {
      failure = explain(error);
    } finally {
      removing.delete(rule.id);
    }
  }
</script>

<h3 class="type-heading">{t.joinRules.title}</h3>
<p class="type-body muted">
  {t.joinRules.intro}
</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list" aria-label={t.joinRules.title}>
    {#each rules as rule (rule.id)}
      <li class="row">
        <div class="text">
          <span class="name">{describeMatch(rule)}</span>
          <span class="type-meta muted">
            {t.joinRules.from(
              providerName(rule.provider_id),
              roleName(rule.role, t.roles),
            )}
          </span>
        </div>
        <span class="type-meta">
          {rule.status === "active" ? t.joinRules.active : t.joinRules.waiting}
        </span>
        <Button
          aria-label={t.joinRules.removeOne(describeMatch(rule))}
          disabled={removing.has(rule.id)}
          onclick={() => void remove(rule)}
        >
          {t.joinRules.remove}
        </Button>
      </li>
    {/each}
  </ul>
  {#if rules.length === 0}
    <p class="type-body muted">{t.joinRules.none}</p>
  {/if}

  {#if providers.length === 0}
    <p class="type-body muted">
      {t.joinRules.noProvider}
    </p>
  {:else}
    <form class="form" onsubmit={add}>
      <Select
        label={t.joinRules.provider}
        options={providerOptions}
        bind:value={providerId}
      />
      <Select
        label={t.joinRules.match}
        options={MATCHES}
        bind:value={matchKind}
      />
      {#if matchKind === "claim"}
        <TextField
          label={t.joinRules.claim}
          bind:value={claim}
          pointer="/claim"
          {problem}
          required
        />
      {/if}
      <TextField
        label={matchKind === "claim"
          ? t.joinRules.value
          : t.joinRules.emailDomain}
        bind:value
        pointer="/value"
        {problem}
        required
      />
      <Select label={t.joinRules.joinsAs} options={ROLES} bind:value={role} />
      {#if general}
        <p class="error" role="alert">{general}</p>
      {/if}
      <div>
        <Button type="submit" variant="primary" loading={adding}>
          {t.joinRules.add}
        </Button>
      </div>
    </form>
  {/if}
</Loaded>

<style>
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

  .name {
    font: var(--type-body-strong);
  }

  .text .type-meta {
    font: var(--type-meta);
  }

  .form {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 32rem;
    margin-block-start: var(--space-4);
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
