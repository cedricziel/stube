<script lang="ts">
  import { onMount } from "svelte";
  import Submission from "./Submission.svelte";

  let { initial }: { initial: string } = $props();
  let secret = $state<string>();
  function changeRequest() {
    secret = location.hash.slice(1);
    history.replaceState(null, "", location.pathname + location.search);
  }
  onMount(() => {
    if (location.hash) changeRequest();
    else secret = initial;
  });
</script>

<svelte:window onhashchange={changeRequest} />
{#if secret !== undefined}
  {#key secret}
    <Submission {secret} />
  {/key}
{/if}
