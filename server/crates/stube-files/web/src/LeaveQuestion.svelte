<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import type { Asking } from "./asking.svelte.ts";
  import { noteTexts } from "./texts/note.ts";

  let { asking }: { asking: Asking } = $props();
  const t = noteTexts().leave;
</script>

{#if asking.question !== undefined}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) asking.answer(false);
      }
    }
    title={t.title}
    description={asking.question}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          asking.answer(false);
        }}
      >
        {t.stay}
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          asking.answer(true);
        }}
      >
        {t.go}
      </Button>
    {/snippet}
  </Dialog>
{/if}
