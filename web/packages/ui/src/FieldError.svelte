<script lang="ts">
  import Icon from "./Icon.svelte";

  let { id, message }: { id: string; message: string } = $props();
</script>

<span {id} class="error"><Icon name="error" size="sm" />{message}</span>

<style>
  .error {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
