<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { Button, MenuButton, TextField, Select } from "@stube/ui";
  import { texts } from "./texts/index.ts";

  interface Draft {
    name: string;
    due: string;
    assignee: string | undefined;
  }
  let {
    initial,
    weekly,
    onPhone,
    options,
    lists,
    note,
    disabled,
    saveDisabled,
    onsave,
    onmove,
    ondelete,
    oncancel,
  }: {
    initial: Draft;
    weekly: boolean;
    /** Only the phone can change its name and date. */
    onPhone: boolean;
    /** Who can do the task. Without them only the person whose list it is can. */
    options: { value: string; label: string }[] | undefined;
    /** The lists that the task can move to. */
    lists: { id: string; name: string }[];
    /** Why the typed values were not saved. */
    note: string;
    disabled: boolean;
    saveDisabled: boolean;
    onsave: (draft: Draft) => void;
    onmove: (list: string) => void;
    ondelete: () => void;
    oncancel: () => void;
  } = $props();

  const t = texts();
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
  const typed = $derived(
    name !== initial.name ||
      due !== initial.due ||
      assignee !== initial.assignee,
  );
  onMount(() => {
    form
      ?.querySelector<HTMLElement>(
        "input:enabled, [role=combobox], .move button:enabled, .actions > button:enabled",
      )
      ?.focus();
  });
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
    <TextField
      label={t.task.name}
      maxlength={200}
      disabled={disabled || onPhone}
      bind:value={name}
    />
    {#if weekly}
      <TextField
        type="date"
        label={t.task.due}
        min="0001-01-01"
        max="9999-12-31"
        required
        disabled={disabled || onPhone}
        bind:value={due}
      />
      {#if onPhone}<small>{t.task.onPhone}</small>{/if}
      {#if options}
        <Select
          label={t.task.assigned}
          {options}
          {disabled}
          bind:value={assignee}
        />
      {/if}
    {/if}
  </div>
  {#if lists.length}
    <div class="move">
      {#if typed || saveDisabled}
        <Button size="sm" disabled>{t.menu.move}</Button>
      {:else}
        <MenuButton
          size="sm"
          label={t.menu.move}
          items={lists.map((list) => ({
            id: list.id,
            label: list.name,
            onselect: () => {
              onmove(list.id);
            },
          }))}
        />
      {/if}
      {#if typed}<small>{t.task.saveFirst}</small>{/if}
    </div>
  {/if}
  <div class="actions">
    <span class="remove">
      <Button variant="quiet" disabled={saveDisabled} onclick={ondelete}>
        {t.delete}
      </Button>
    </span>
    <Button {disabled} onclick={oncancel}>{t.cancel}</Button>
    <Button
      type="submit"
      variant="primary"
      disabled={saveDisabled || incomplete}
    >
      {t.save}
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
  .move {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  small {
    font: var(--type-label);
    color: var(--ink-muted);
  }
  .remove {
    margin-inline-end: auto;
  }
</style>
