<script lang="ts">
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import { dialogTexts } from "./texts/dialogs.ts";

  let {
    open = $bindable(false),
    title,
    action,
    initial,
    description,
    oninput,
    submit: apply,
    onclose,
  }: {
    open?: boolean;
    title: string;
    /** The submit button's label. */
    action: string;
    /** The name the field starts with each time the dialog opens. */
    initial: string;
    /** What the name does, below the field. */
    description?: string | undefined;
    /** Called with the name while it is typed. */
    oninput?: ((name: string) => void) | undefined;
    /** Applies the name; a rejection with a problem shows its detail on the field. */
    submit: (name: string) => Promise<void>;
    /** Called once the dialog is closed and focus is back on its opener. */
    onclose?: (() => void) | undefined;
  } = $props();

  const t = dialogTexts();
  const id = $props.id();
  let name = $state("");
  let error = $state<string | undefined>();
  let busy = $state(false);
  /** Counts openings, so an answer from an earlier one is ignored. */
  let opening = 0;
  // Each opening starts afresh; a live update of `initial` must not overwrite what is typed.
  $effect.pre(() => {
    if (!open) {
      opening += 1;
      busy = false;
      return;
    }
    name = untrack(() => initial);
    error = undefined;
  });

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const trimmed = name.trim();
    if (trimmed === "") {
      error = t.enterName;
      return;
    }
    if (/[/\\]/.test(trimmed)) {
      error = t.badName;
      return;
    }
    const mine = opening;
    busy = true;
    error = undefined;
    try {
      await apply(trimmed);
      if (mine === opening) open = false;
    } catch (failure) {
      // Closed meanwhile: the outcome no longer has a field to show on.
      if (mine !== opening) return;
      if (!(failure instanceof ProblemError)) error = t.noAnswer;
      else if (failure.type === "urn:stube:problem:files:name-conflict")
        error = t.taken;
      else error = t.refused(failure.detail ?? failure.title);
    } finally {
      if (mine === opening) busy = false;
    }
  }
</script>

<Dialog bind:open {title} {onclose}>
  <form id="{id}-form" onsubmit={submit}>
    <TextField
      label={t.name}
      bind:value={name}
      {error}
      {description}
      oninput={() => oninput?.(name)}
      onfocus={(event: FocusEvent & { currentTarget: HTMLInputElement }) => {
        const field = event.currentTarget;
        // Safari puts the cursor into the field after this event, so the name is selected then.
        queueMicrotask(() => {
          field.select();
        });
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
      {t.cancel}
    </Button>
    <Button variant="primary" type="submit" form="{id}-form" loading={busy}>
      {action}
    </Button>
  {/snippet}
</Dialog>
