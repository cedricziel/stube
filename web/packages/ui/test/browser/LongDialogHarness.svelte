<script lang="ts">
  import { Button, Dialog, TextField } from "../../src/index.ts";

  let { body = false, field = false }: { body?: boolean; field?: boolean } =
    $props();
  let name = $state("");
  let open = $state(true);
</script>

<Dialog
  bind:open
  title="„Elternabend in der Grundschule“ löschen?"
  description="Der Termin wird für alle im Haushalt und auf ihren Handys gelöscht. Nach dem Wiederherstellen siehst nur du ihn. Gelöschte Termine lassen sich 30 Tage lang wiederherstellen."
>
  {#if body}
    <p>Du kannst ihn 30 Tage lang wiederherstellen.</p>
  {/if}
  {#if field}
    <TextField label="Name" bind:value={name} />
  {/if}
  {#snippet actions()}
    <Button onclick={() => (open = false)}>Abbrechen</Button>
    <Button variant="danger">Termin löschen</Button>
  {/snippet}
</Dialog>
