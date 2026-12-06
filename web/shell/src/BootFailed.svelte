<script lang="ts">
  import { Button, EmptyState } from "@stube/ui";
</script>

<main class="failed">
  <EmptyState
    icon="error"
    tone="danger"
    title="Stube could not start"
    description="The server did not answer as expected. Try again in a moment."
  >
    {#snippet actions()}
      <Button
        variant="primary"
        onclick={() => {
          location.reload();
        }}
      >
        Try again
      </Button>
    {/snippet}
  </EmptyState>
</main>

<style>
  .failed {
    display: grid;
    place-items: center;
    min-height: 100%;
  }
</style>
