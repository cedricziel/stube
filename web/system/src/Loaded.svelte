<script lang="ts" generics="T">
  import { Button, ProblemView, Spinner } from "@stube/ui";
  import { type Snippet, untrack } from "svelte";
  import { asProblem } from "./api.ts";
  import { texts } from "./texts/index.ts";

  const t = texts();

  let {
    load,
    children,
  }: {
    /** Runs on mount and again on "Try again". */
    load: () => Promise<T>;
    children: Snippet<[T]>;
  } = $props();

  let loading = $state(untrack(() => load()));
  const again = () => {
    loading = load();
  };
</script>

{#await loading}
  <Spinner />
{:then data}
  {@render children(data)}
{:catch error}
  {const problem = $derived(asProblem(error))}
  <ProblemView {problem} onretry={again} />
  <!-- An unreachable server or a plain failure answer, for which `ProblemView` offers nothing. -->
  {#if problem.type === "about:blank"}
    <Button onclick={again}>{t.common.tryAgain}</Button>
  {/if}
{/await}
