<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon, TextField } from "@stube/ui";
  import { retriesWithSameKey } from "./albums.ts";
  import {
    isProblem,
    MAX_NAME,
    namePerson,
    type Person,
    type Reread,
  } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  let {
    open = $bindable(false),
    api,
    signal,
    person,
    onsaved,
    onrefresh,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The person as last read; its `revision` is what a save is held against. */
    person: Person;
    onsaved: (saved: Person) => void;
    /** Reads the person again after somebody else changed them. */
    onrefresh: () => Promise<Reread>;
  } = $props();

  const texts = peopleTexts();
  const formId = $props.id();
  let form: HTMLFormElement | undefined = $state();
  let name = $state("");
  let fault: string | undefined = $state();
  let message: string | null = $state(null);
  let saving = $state(false);
  /** The request whose answer was lost, so that sending it again names nobody twice. */
  let unanswered: { readonly request: string; readonly key: string } | null =
    null;
  /** The name may not be the one in `person` any more: an answer was lost, or reading them again failed. */
  let uncertain = false;

  $effect(() => {
    if (!open) return;
    untrack(() => {
      name = person.name ?? "";
      fault = undefined;
      message = null;
      unanswered = null;
      uncertain = false;
    });
  });

  async function refuse(why: string): Promise<void> {
    fault = why;
    await tick();
    form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    message = null;
    const wanted = name.trim();
    // Only a name that is there can be taken away.
    if (!uncertain && wanted === "" && !person.name)
      return refuse(texts.name.missing);
    if (Array.from(wanted).length > MAX_NAME)
      return refuse(texts.name.long(MAX_NAME));
    fault = undefined;
    if (!uncertain && wanted === (person.name ?? "")) {
      open = false;
      return;
    }
    const request = JSON.stringify([person.revision, wanted]);
    if (unanswered?.request !== request)
      unanswered = { request, key: crypto.randomUUID() };
    const before = person.name ?? null;
    saving = true;
    try {
      onsaved(
        await namePerson(
          api,
          person,
          wanted === "" ? null : wanted,
          unanswered.key,
          signal,
        ),
      );
      open = false;
    } catch (error) {
      if (signal.aborted) return;
      if (retriesWithSameKey(error)) uncertain = true;
      else unanswered = null;
      if (isProblem(error, 400)) await refuse(texts.name.unusable);
      else if (isProblem(error, 404)) message = texts.name.gone;
      else if (isProblem(error, 412)) {
        const reread = await onrefresh();
        const now = person.name ?? null;
        uncertain = reread === "failed";
        if (reread === "read" && wanted === (now ?? "")) {
          // Somebody else, or a request whose answer was lost, did it already.
          open = false;
          return;
        }
        const changed = texts.name.changed(now === before ? null : now);
        message = {
          read: changed,
          gone: texts.name.gone,
          failed: texts.name.failed,
        }[reread];
      } else message = texts.name.failed;
    } finally {
      saving = false;
    }
  }
</script>

<Dialog
  bind:open
  title={person.name ? texts.rename : texts.addName}
  locked={saving}
>
  <form id={formId} bind:this={form} class="form" novalidate onsubmit={submit}>
    <TextField
      label={texts.name.label}
      bind:value={name}
      error={fault}
      description={texts.name.audience}
      autocomplete="off"
      oninput={() => {
        fault = undefined;
      }}
    />
    <div role="alert">
      {#if message}<p><Icon name="error" size="sm" />{message}</p>{/if}
    </div>
  </form>
  {#snippet actions()}
    <Button
      disabled={saving}
      onclick={() => {
        open = false;
      }}
    >
      {texts.name.cancel}
    </Button>
    <Button type="submit" form={formId} variant="primary" loading={saving}>
      {texts.name.save}
    </Button>
  {/snippet}
</Dialog>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }
  p {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
