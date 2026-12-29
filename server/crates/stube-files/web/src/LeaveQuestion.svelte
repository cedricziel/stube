<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import type { Asking } from "./asking.svelte.ts";

  let { asking }: { asking: Asking } = $props();
</script>

{#if asking.question !== undefined}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) asking.answer(false);
      }
    }
    title="Leave without saving?"
    description={asking.question}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          asking.answer(false);
        }}
      >
        Keep editing
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          asking.answer(true);
        }}
      >
        Leave without saving
      </Button>
    {/snippet}
  </Dialog>
{/if}
