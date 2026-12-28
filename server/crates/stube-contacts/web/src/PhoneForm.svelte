<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import { base, denied, request } from "./api.ts";

  interface Edited {
    href: string;
    revision: string;
    name: string;
    phone: string;
  }
  let {
    ctx,
    contact,
    done,
    refused,
  }: {
    ctx: ModuleContext;
    /** The contact whose first number changes. Without it the form makes a new one. */
    contact: Edited | undefined;
    done: (notice?: string) => void;
    refused: (problem: ProblemError) => void;
  } = $props();
  let name = $state("");
  let phone = $state(untrack(() => contact?.phone ?? ""));
  let saving = $state(false);
  let notice = $state("");
  let retry = $state<{ key: string; started: number }>();
  let form: HTMLFormElement | undefined = $state();
  onMount(() => form?.querySelector("input")?.focus());

  async function save() {
    if (saving) return;
    const attempt = retry ?? { key: crypto.randomUUID(), started: Date.now() };
    // The gateway forgets keys after 24 hours. Leave a margin for delivery.
    if (retry && Date.now() - attempt.started >= 23 * 60 * 60 * 1000) {
      done(
        "This save is too old to retry. Check the list before saving again.",
      );
      return;
    }
    notice = "";
    saving = true;
    try {
      await request(ctx, contact ? base + "/phone" : base, {
        method: contact ? "PUT" : "POST",
        headers: {
          "Content-Type": "application/json",
          "Idempotency-Key": '"' + attempt.key + '"',
        },
        body: JSON.stringify(
          contact
            ? {
                href: contact.href,
                revision: contact.revision,
                phone: phone.trim(),
              }
            : { name: name.trim(), phone: phone.trim() },
        ),
      });
      done("Contact saved.");
    } catch (error) {
      if (ctx.signal.aborted) return;
      const status = error instanceof ProblemError ? error.status : 0;
      if (denied(error) || status === 404) refused(error as ProblemError);
      else if (status === 412)
        done(
          "This contact changed elsewhere. Check the latest number before editing again.",
        );
      else if (status === 400 || status === 422 || status === 507) {
        retry = undefined;
        notice =
          status === 507
            ? "The household address book is full."
            : "Check the name and phone number. Use digits and standard phone punctuation.";
      } else {
        retry = attempt;
        notice = "Couldn’t confirm the save. Retry to check the same change.";
      }
    } finally {
      saving = false;
    }
  }
</script>

<form
  bind:this={form}
  onsubmit={(event) => {
    event.preventDefault();
    void save();
  }}
>
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if contact}<strong>First number for <bdi>{contact.name}</bdi></strong>
  {:else}<TextField
      label="Name"
      required
      maxlength={128}
      autocomplete="off"
      disabled={saving || !!retry}
      bind:value={name}
    />{/if}
  <TextField
    label="Phone number"
    type="tel"
    required
    maxlength={64}
    autocomplete="off"
    disabled={saving || !!retry}
    bind:value={phone}
  />
  <div class="actions">
    <Button
      disabled={saving}
      onclick={() => {
        done();
      }}
    >
      Cancel
    </Button>
    <Button variant="primary" type="submit" disabled={saving}>
      {saving
        ? "Saving…"
        : retry
          ? "Retry save"
          : contact
            ? "Save number"
            : "Share contact"}
    </Button>
  </div>
</form>

<style>
  form {
    display: grid;
    gap: var(--space-3);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
