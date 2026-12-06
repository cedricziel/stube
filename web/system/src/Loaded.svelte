<script lang="ts" generics="T">
  import { ProblemView, Spinner } from "@stube/ui";
  import { type Snippet, untrack } from "svelte";
  import { asProblem } from "./api.ts";

  let {
    load,
    children,
  }: {
    /** Runs on mount and again on "Try again". */
    load: () => Promise<T>;
    children: Snippet<[T]>;
  } = $props();

  let loading = $state(untrack(() => load()));
</script>

{#await loading}
  <Spinner />
{:then data}
  {@render children(data)}
{:catch error}
  <ProblemView
    problem={asProblem(error)}
    onretry={() => {
      loading = load();
    }}
  />
{/await}
