<script lang="ts">
  import { onMount } from "svelte";
  import { clearLeftover } from "./share/media.ts";
  import type { Grant } from "./share/redeem.ts";
  // Part of the page: a part fetched later can fail on a weak signal for good.
  import View from "./share/View.svelte";
  import Submission from "./Submission.svelte";

  let { initial }: { initial: string } = $props();
  let secret = $state<string>();
  /** Set once the link turned out to be one to look at. */
  let view = $state.raw<{ grant: Grant; password: string | undefined }>();
  function changeRequest() {
    secret = location.hash.slice(1);
    view = undefined;
    history.replaceState(null, "", location.pathname + location.search);
  }
  onMount(() => {
    void clearLeftover();
    if (location.hash) changeRequest();
    else secret = initial;
  });
</script>

<svelte:window onhashchange={changeRequest} />
{#if secret !== undefined}
  {#key secret}
    {#if view}
      <View {secret} {...view} />
    {:else}
      <Submission
        {secret}
        onview={(grant: Grant, password: string | undefined) =>
          (view = { grant, password })}
      />
    {/if}
  {/key}
{/if}
