<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Button, TextField, Select } from "@stube/ui";

  interface Draft {
    name: string;
    due: string;
    assignee: string | undefined;
  }
  let {
    initial,
    weekly,
    options,
    note,
    disabled,
    saveDisabled,
    onsave,
    ondelete,
    oncancel,
  }: {
    initial: Draft;
    weekly: boolean;
    /** Who can do the task. Without them only the person whose list it is can. */
    options: { value: string; label: string }[] | undefined;
    /** Why the typed values were not saved. */
    note: string;
    disabled: boolean;
    saveDisabled: boolean;
    onsave: (draft: Draft) => void;
    ondelete: () => void;
    oncancel: () => void;
  } = $props();

  // A refresh while editing must not overwrite what is being typed.
  let name = $state(untrack(() => initial.name));
  let due = $state(untrack(() => initial.due));
  let assignee = $state(untrack(() => initial.assignee));
  let form: HTMLFormElement | undefined = $state();
  // Someone who left stays the value although the field shows no one.
  const assigned = $derived(
    !options || options.some((o) => o.value === assignee),
  );
  const incomplete = $derived(!name.trim() || (weekly && (!due || !assigned)));
  onMount(() => form?.querySelector("input")?.focus());
</script>

<form
  data-editor
  bind:this={form}
  onsubmit={(e) => {
    e.preventDefault();
    if (!saveDisabled && !incomplete) onsave({ name, due, assignee });
  }}
>
  {#if note}<p role="alert">{note}</p>{/if}
  <div class="fields">
    <TextField label="Name" maxlength={200} {disabled} bind:value={name} />
    {#if weekly}
      <TextField
        type="date"
        label="Due date"
        min="0001-01-01"
        max="9999-12-31"
        required
        {disabled}
        bind:value={due}
      />
      {#if options}
        <Select
          label="Assigned to"
          {options}
          {disabled}
          bind:value={assignee}
        />
      {/if}
    {/if}
  </div>
  <div class="actions">
    <span class="remove">
      <Button variant="quiet" disabled={saveDisabled} onclick={ondelete}>
        Delete
      </Button>
    </span>
    <Button {disabled} onclick={oncancel}>Cancel</Button>
    <Button
      type="submit"
      variant="primary"
      disabled={saveDisabled || incomplete}
    >
      Save
    </Button>
  </div>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-3);
    flex: 1;
    min-width: 0;
  }
  p {
    margin: 0;
  }
  .fields {
    display: grid;
    gap: var(--space-3);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .remove {
    margin-inline-end: auto;
  }
</style>
