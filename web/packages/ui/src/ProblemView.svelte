<script lang="ts">
  import { uiTexts } from "./texts/index.ts";
  import type { ProblemError } from "@stube/sdk";
  import Button from "./Button.svelte";
  import EmptyState from "./EmptyState.svelte";
  import { presentProblem } from "./problem.ts";

  const t = uiTexts();

  let {
    problem,
    onretry,
    onsignin,
  }: {
    problem: ProblemError;
    /** Offered for problems that trying again (or reloading) can fix. */
    onretry?: () => void;
    /** Offered for `unauthenticated` and `step-up-required`. */
    onsignin?: () => void;
  } = $props();

  const presentation = $derived(presentProblem(problem.type, t));
  const run = $derived(
    presentation.action?.kind === "signin" ? onsignin : onretry,
  );
</script>

{#snippet actions()}
  {#if presentation.action && run}
    <Button onclick={run}>{presentation.action.label}</Button>
  {/if}
{/snippet}

<div role="alert">
  <EmptyState
    icon={presentation.icon}
    tone="danger"
    title={problem.title}
    description={problem.detail}
    actions={presentation.action && run ? actions : undefined}
  />
</div>
