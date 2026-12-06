<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Select, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, explain, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { JoinRule, JoinRules, TrustedProvider } from "./api.ts";
  import { ROLE_LABELS } from "./roles.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const MATCHES = [
    { value: "email_domain", label: "Email domain" },
    { value: "claim", label: "Claim" },
  ] as const;
  const ROLES = (["member", "guest"] as const).map((value) => ({
    value,
    label: ROLE_LABELS[value],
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
  /** Kept until the rule is created, so trying again cannot add it twice. */
  let key = crypto.randomUUID();
  /** The request body `key` belongs to; a different rule is a new request. */
  let keyFor = "";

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
      ? `Verified email at ${rule.value}`
      : `Claim ${rule.claim ?? "(unnamed)"} is ${rule.value}`;

  async function load(): Promise<void> {
    const { data } = await call<JoinRules>(
      ctx.api,
      "GET",
      "/household/join-rules",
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
    const sent = JSON.stringify(body);
    if (keyFor !== sent) {
      key = crypto.randomUUID();
      keyFor = sent;
    }
    try {
      const { data } = await call<JoinRule>(
        ctx.api,
        "POST",
        "/household/join-rules",
        { body, idempotencyKey: key, signal: ctx.signal },
      );
      keyFor = "";
      rules = [...rules, data];
      claim = "";
      value = "";
      ctx.toast(
        "Rule added. It admits nobody until an instance admin approves it.",
      );
    } catch (error) {
      problem = asProblem(error);
      // The server stores a refusal under its key; only an unanswered request, a server
      // failure or one still running (409) keeps the key for the next try.
      if (problem.status > 0 && problem.status < 500 && problem.status !== 409)
        keyFor = "";
    } finally {
      adding = false;
    }
  }

  async function remove(rule: JoinRule): Promise<void> {
    removing.add(rule.id);
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/household/join-rules/${encodeURIComponent(rule.id)}`,
        { signal: ctx.signal },
      );
      rules = rules.filter((r) => r.id !== rule.id);
      ctx.toast("Rule removed.");
    } catch (error) {
      failure = explain(error);
    } finally {
      removing.delete(rule.id);
    }
  }
</script>

<h3 class="type-heading">Join rules</h3>
<p class="type-meta muted">
  People who sign in through a trusted provider and match a rule are asked
  whether to join. Without rules, people join only by invitation.
</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list" aria-label="Join rules">
    {#each rules as rule (rule.id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{describeMatch(rule)}</span>
          <span class="type-meta muted">
            {providerName(rule.provider_id)} · joins as {ROLE_LABELS[rule.role]}
          </span>
        </div>
        <span class="type-meta">
          {rule.status === "active"
            ? "Active"
            : "Waiting for an instance admin"}
        </span>
        <Button
          aria-label="Remove rule {describeMatch(rule)}"
          disabled={removing.has(rule.id)}
          onclick={() => void remove(rule)}
        >
          Remove
        </Button>
      </li>
    {/each}
  </ul>
  {#if rules.length === 0}
    <p class="type-meta">No rules yet: the household is invite-only.</p>
  {/if}

  {#if providers.length === 0}
    <p class="type-meta">
      No sign-in provider is trusted for joining households. An instance admin
      can trust one.
    </p>
  {:else}
    <form class="form" onsubmit={add}>
      <Select
        label="Provider"
        options={providerOptions}
        bind:value={providerId}
      />
      <Select label="Match" options={MATCHES} bind:value={matchKind} />
      {#if matchKind === "claim"}
        <TextField
          label="Claim"
          bind:value={claim}
          pointer="/claim"
          {problem}
          required
        />
      {/if}
      <TextField
        label={matchKind === "claim" ? "Value" : "Email domain"}
        bind:value
        pointer="/value"
        {problem}
        required
      />
      <Select label="Joins as" options={ROLES} bind:value={role} />
      {#if general}
        <p class="error" role="alert">{general}</p>
      {/if}
      <div>
        <Button type="submit" variant="primary" loading={adding}>
          Add rule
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
