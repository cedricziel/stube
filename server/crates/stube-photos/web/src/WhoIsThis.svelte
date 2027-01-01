<script lang="ts">
  import { tick, untrack } from "svelte";
  import { ProblemError, type ApiAccess } from "@stube/sdk";
  import {
    Button,
    Cover,
    Dialog,
    focusedElement,
    Icon,
    IconButton,
    TextField,
  } from "@stube/ui";
  import { retriesWithSameKey } from "./albums.ts";
  import type { Face } from "./faces.ts";
  import {
    assignFace,
    faceUrl,
    isProblem,
    listPeople,
    MAX_NAME,
    mergePeople,
    namePerson,
    pictureOf,
    readPerson,
    type Person,
  } from "./people.ts";
  import PersonRow from "./PersonRow.svelte";
  import { peopleTexts } from "./texts/people-en.ts";

  /**
   * Who a face in a photo is: opens their photos, names them, or says that it is somebody else.
   * Somebody whom Stube found but nobody named gets the name on all their photos; any other answer
   * is about this face alone.
   */
  let {
    open = $bindable(false),
    api,
    signal,
    face,
    onphotos,
    onsaved,
    onchanged,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    face: Face;
    /** Opens the photos of the person, by their global id. */
    onphotos: (person: string) => void;
    /** The face has another name now, or none; `message` says which. */
    onsaved: (message: string) => void;
    /** The face is not what it was when the photo was read. */
    onchanged: () => void;
  } = $props();

  type Named = Person & { readonly name: string };
  type Answer =
    | { readonly is: "new"; readonly name: string }
    | { readonly is: "known"; readonly person: Named }
    | { readonly is: "nobody" };

  /** The most people offered at once. */
  const OFFERED = 8;
  const WAIT_MS = 200;

  /** Somebody else named the person since the photo was read. */
  class NamedMeanwhile extends Error {}

  const all = peopleTexts();
  const texts = all.faces;
  const formId = $props.id();
  const named = $derived(face.person?.name ?? null);
  /** Somebody without a name yet, whose other photos the answer is about too. */
  const group = $derived(
    face.person && !face.person.name ? face.person.id : null,
  );
  let asking = $state(false);
  let name = $state("");
  let chosen: Named | null = $state.raw(null);
  let offered: readonly Named[] = $state.raw([]);
  let fault: string | undefined = $state();
  let message: string | null = $state(null);
  let saving = $state(false);
  /** Who may not change people sees who it is, and nothing to press but their photos. */
  let denied = $state(false);
  let body: HTMLElement | undefined = $state();
  /** The name of which the member was told that somebody has it already. */
  let warned: string | null = null;
  /** The request whose answer was lost, so that sending it again does nothing twice. */
  let unanswered: { readonly request: string; readonly key: string } | null =
    null;
  let read: Person | null = null;
  /** Whether the member is asked before two become one person, which cannot be undone. */
  let joining = $state(false);

  // Before the dialog opens, which gives the focus to the first thing in it.
  $effect.pre(() => {
    if (!open) return;
    untrack(() => {
      asking = named === null;
      name = "";
      chosen = null;
      offered = [];
      fault = undefined;
      message = null;
      denied = false;
      warned = null;
      unanswered = null;
      read = null;
      joining = false;
    });
  });

  const fold = (text: string): string => text.trim().toLocaleLowerCase();

  async function find(beginning: string, stop: AbortSignal): Promise<Named[]> {
    const { items } = await listPeople(api, null, stop, true, beginning);
    return items.filter((person): person is Named => Boolean(person.name));
  }

  // Whoever is called so already is offered while the name is typed, and the most frequent before.
  $effect(() => {
    if (!open || !asking || chosen) return;
    const beginning = name.trim();
    const mine = new AbortController();
    const timer = setTimeout(
      () => {
        void find(beginning, AbortSignal.any([signal, mine.signal])).then(
          (found) => {
            if (!mine.signal.aborted)
              offered = found
                .filter(
                  ({ id, hidden }) =>
                    id !== face.person?.id && (!hidden || beginning !== ""),
                )
                .slice(0, OFFERED);
          },
          // The name can be typed without them, and is looked up again before it is saved.
          () => undefined,
        );
      },
      beginning === "" ? 0 : WAIT_MS,
    );
    return () => {
      clearTimeout(timer);
      mine.abort();
    };
  });

  /** Gives the focus back to the dialog when what had it is gone. */
  async function keepFocus(): Promise<void> {
    await tick();
    const dialog = body?.closest("dialog");
    if (!dialog || dialog.contains(focusedElement())) return;
    (body?.querySelector<HTMLElement>("input") ?? dialog).focus();
  }

  function ask(): Promise<void> {
    asking = true;
    return keepFocus();
  }

  async function refuse(why: string): Promise<void> {
    fault = why;
    await tick();
    body?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    message = null;
    if (chosen) {
      const answer: Answer = { is: "known", person: chosen };
      // Asked once: the same answer again was confirmed before.
      if (group && unanswered?.request !== asText(answer)) {
        joining = true;
        return keepFocus();
      }
      return send(answer);
    }
    const wanted = name.trim();
    if (wanted === "") return refuse(all.name.missing);
    if (Array.from(wanted).length > MAX_NAME)
      return refuse(all.name.long(MAX_NAME));
    fault = undefined;
    const repeated =
      unanswered?.request === asText({ is: "new", name: wanted });
    if (!repeated && warned !== fold(wanted)) {
      saving = true;
      try {
        const same = (await find(wanted, signal)).filter(
          (person) => fold(person.name) === fold(wanted),
        );
        const other = same.filter(({ id }) => id !== face.person?.id);
        if (same.length > 0) {
          warned = fold(wanted);
          offered = other.slice(0, OFFERED);
          message =
            other.length > 0 ? texts.exists(wanted) : texts.already(wanted);
          return;
        }
      } catch (error) {
        if (signal.aborted) return;
        explain(error);
        await keepFocus();
        return;
      } finally {
        saving = false;
      }
    }
    await send({ is: "new", name: wanted });
  }

  /** Sends `answer` with `key`, in the way that fits what the face is now. */
  async function request(answer: Answer, key: string): Promise<void> {
    if (answer.is === "nobody")
      return assignFace(api, face.id, { person: null }, key, signal);
    if (!group)
      return assignFace(
        api,
        face.id,
        answer.is === "known"
          ? { person: answer.person.id }
          : { person: null, name: answer.name },
        key,
        signal,
      );
    // Read once: the same request again has to name the same revision.
    if (!read) {
      const now = await readPerson(api, group, signal);
      // The answer was given about somebody without a name.
      if (now.name) throw new NamedMeanwhile();
      read = now;
    }
    if (answer.is === "known")
      await mergePeople(api, answer.person, { id: group }, key, signal);
    else await namePerson(api, read, answer.name, key, signal);
  }

  const asText = (answer: Answer): string =>
    JSON.stringify([
      answer.is,
      answer.is === "new" ? answer.name : "",
      answer.is === "known" ? answer.person.id : "",
    ]);

  async function send(answer: Answer): Promise<void> {
    if (saving) return;
    const wanted = asText(answer);
    if (unanswered?.request !== wanted) {
      unanswered = { request: wanted, key: crypto.randomUUID() };
      read = null;
    }
    saving = true;
    message = null;
    try {
      await request(answer, unanswered.key);
      open = false;
      onsaved(
        answer.is === "nobody"
          ? texts.taken(named ?? "")
          : texts.saved(answer.is === "new" ? answer.name : answer.person.name),
      );
    } catch (error) {
      if (signal.aborted) return;
      joining = false;
      if (!retriesWithSameKey(error)) unanswered = null;
      if (isProblem(error, 400)) await refuse(all.name.unusable);
      else explain(error);
    } finally {
      saving = false;
    }
    if (open) await keepFocus();
  }

  function explain(error: unknown): void {
    if (isProblem(error, 403)) {
      denied = true;
      message = texts.denied;
    } else if (
      error instanceof NamedMeanwhile ||
      (error instanceof ProblemError &&
        [404, 409, 412].includes(error.status) &&
        !retriesWithSameKey(error))
    ) {
      message = texts.gone;
      onchanged();
    } else message = texts.failed;
  }

  function photos(): void {
    if (!face.person) return;
    open = false;
    onphotos(face.person.id);
  }
</script>

<Dialog
  bind:open
  title={joining
    ? all.same.question
    : asking
      ? all.unnamed
      : (named ?? all.unnamed)}
  locked={saving}
>
  <div class="body" bind:this={body}>
    <div class="picture">
      <Cover src={pictureOf(api, face.id)} icon="people" shape="round" />
    </div>
    {#if joining && chosen}
      <p class="said" role="alert">{texts.joins(chosen.name)}</p>
    {:else if asking && !denied}
      <form id={formId} class="form" novalidate onsubmit={submit}>
        <TextField
          label={all.name.label}
          bind:value={name}
          error={fault}
          description={group ? texts.everywhere : texts.onlyHere}
          autocomplete="off"
          oninput={() => {
            fault = undefined;
            message = null;
            chosen = null;
          }}
        />
        {#if message}{@render said()}{/if}
        {#if offered.length > 0}
          <div role="group" aria-labelledby="{formId}-known">
            <h3 id="{formId}-known">{texts.known}</h3>
            <div class="known">
              {#each offered as person (person.id)}
                <PersonRow
                  picture={faceUrl(api, person)}
                  name={person.name}
                  detail={person.hidden ? all.hidden : undefined}
                  aria-pressed={chosen?.id === person.id}
                  disabled={saving}
                  onclick={() => {
                    chosen = person;
                    name = person.name;
                    fault = undefined;
                    message = null;
                  }}
                />
              {/each}
            </div>
          </div>
        {/if}
      </form>
      {#if named}
        <div>
          <Button
            variant="quiet"
            disabled={saving}
            onclick={() => void send({ is: "nobody" })}
          >
            {texts.nobody(named)}
          </Button>
        </div>
      {/if}
    {:else if message}
      {@render said()}
    {/if}
  </div>
  {#snippet corner()}
    <IconButton
      label={all.close}
      icon="close"
      disabled={saving}
      onclick={() => {
        open = false;
      }}
    />
  {/snippet}
  {#snippet actions()}
    {#if joining && chosen}
      {const person = $derived(chosen)}
      <Button
        disabled={saving}
        onclick={() => {
          joining = false;
          void keepFocus();
        }}
      >
        {all.same.back}
      </Button>
      <Button
        variant="primary"
        loading={saving}
        onclick={() => void send({ is: "known", person })}
      >
        {all.same.confirm}
      </Button>
    {:else if asking && !denied}
      {#if group}
        <Button disabled={saving} onclick={photos}>{texts.photos}</Button>
      {/if}
      <Button type="submit" form={formId} variant="primary" loading={saving}>
        {all.name.save}
      </Button>
    {:else if face.person}
      {#if !denied}
        <Button onclick={ask}>{texts.somebodyElse}</Button>
      {/if}
      <Button variant="primary" onclick={photos}>{texts.photos}</Button>
    {/if}
  {/snippet}
</Dialog>

{#snippet said()}
  <p class="said" role="alert"><Icon name="info" size="sm" />{message}</p>
{/snippet}

<style>
  .body,
  .form {
    display: grid;
    gap: var(--space-4);
  }
  .picture {
    inline-size: calc(var(--space-16) * 1.5);
    margin-inline: auto;
  }
  h3 {
    margin: 0 0 var(--space-1);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .known {
    display: grid;
    grid-template-columns: repeat(
      auto-fill,
      minmax(min(100%, calc(var(--space-16) * 2.5)), 1fr)
    );
    gap: var(--space-1);
  }
  .said {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin: 0;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .said :global(svg) {
    flex: none;
  }
</style>
