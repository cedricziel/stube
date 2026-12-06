<script lang="ts">
  import { Button, Dialog, TextField } from "@stube/ui";
  import { toProblem } from "./api.ts";

  let {
    open = $bindable(false),
    create,
  }: {
    open?: boolean;
    /** Creates the folder; a rejection with a problem shows its detail on the field. */
    create: (name: string) => Promise<void>;
  } = $props();

  const id = $props.id();
  const DEFAULT = "New folder";
  let name = $state(DEFAULT);
  let error = $state<string | undefined>();
  let busy = $state(false);
  /** Counts openings, so an answer from an earlier one is ignored. */
  let opening = 0;

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const trimmed = name.trim();
    if (trimmed === "") {
      error = "Enter a name.";
      return;
    }
    const mine = opening;
    busy = true;
    error = undefined;
    try {
      await create(trimmed);
      if (mine === opening) open = false;
    } catch (failure) {
      // Closed meanwhile: the outcome no longer has a field to show on.
      if (mine !== opening) return;
      const problem = toProblem(failure);
      error = problem.detail ?? problem.title;
    } finally {
      if (mine === opening) busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title="New folder"
  onclose={() => {
    opening += 1;
    busy = false;
    name = DEFAULT;
    error = undefined;
  }}
>
  <form id="{id}-form" onsubmit={submit}>
    <TextField
      label="Name"
      bind:value={name}
      {error}
      onfocus={(event: FocusEvent & { currentTarget: HTMLInputElement }) => {
        event.currentTarget.select();
      }}
    />
  </form>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button variant="primary" type="submit" form="{id}-form" loading={busy}>
      Create
    </Button>
  {/snippet}
</Dialog>
