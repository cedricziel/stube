<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { call, explain } from "../../api.ts";
  import { dateTime } from "../../format.ts";
  import Loaded from "../../Loaded.svelte";
  import {
    createPasskey,
    passkeysSupported,
    type RegistrationStart,
  } from "./webauthn.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  interface Passkey {
    readonly id: string;
    readonly name: string;
    readonly possibly_cloned: boolean;
    readonly created_at: string;
    readonly last_used_at: string | null;
  }

  const supported = passkeysSupported();
  let passkeys: Passkey[] = $state([]);
  let name = $state("");
  let adding = $state(false);
  const removing = new SvelteSet<string>();
  let failure: string | null = $state(null);

  async function load(): Promise<void> {
    const { data } = await call<{ items: Passkey[] }>(
      ctx.api,
      "GET",
      "/me/passkeys",
      { signal: ctx.signal },
    );
    passkeys = data.items;
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (adding) return;
    adding = true;
    failure = null;
    const label = name.trim() || "Passkey";
    try {
      const { data: start } = await call<RegistrationStart>(
        ctx.api,
        "POST",
        "/me/passkeys/registration",
        { signal: ctx.signal },
      );
      const credential = await createPasskey(
        start.options.publicKey,
        ctx.signal,
      );
      if (!credential) {
        failure = "No passkey was added.";
        return;
      }
      const { data } = await call<{ id: string; name: string }>(
        ctx.api,
        "POST",
        "/me/passkeys/registration/finish",
        {
          body: { ceremony: start.ceremony, name: label, credential },
          signal: ctx.signal,
        },
      );
      passkeys = [
        ...passkeys,
        {
          id: data.id,
          name: data.name,
          possibly_cloned: false,
          created_at: new Date().toISOString(),
          last_used_at: null,
        },
      ];
      name = "";
      ctx.toast("Passkey added.");
    } catch (error) {
      failure = explain(error);
    } finally {
      adding = false;
    }
  }

  async function remove(passkey: Passkey): Promise<void> {
    if (removing.has(passkey.id)) return;
    removing.add(passkey.id);
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/me/passkeys/${encodeURIComponent(passkey.id)}`,
        { signal: ctx.signal },
      );
      passkeys = passkeys.filter((p) => p.id !== passkey.id);
      ctx.toast(`${passkey.name} was removed.`);
    } catch (error) {
      failure = explain(error);
    } finally {
      removing.delete(passkey.id);
    }
  }
</script>

<section aria-labelledby="passkeys-heading">
  <h3 id="passkeys-heading" class="type-heading">Passkeys</h3>
  <Loaded {load}>
    {#if passkeys.length === 0}
      <p class="muted">No passkeys yet.</p>
    {:else}
      <ul class="list">
        {#each passkeys as passkey (passkey.id)}
          <li class="row">
            <div class="text">
              <span class="type-body-strong">{passkey.name}</span>
              <span class="type-meta muted">
                {[
                  `added ${dateTime(ctx.session, passkey.created_at)}`,
                  passkey.last_used_at &&
                    `last used ${dateTime(ctx.session, passkey.last_used_at)}`,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              {#if passkey.possibly_cloned}
                <span class="type-meta warning">
                  This passkey may have been copied. Remove it unless you copied
                  it yourself.
                </span>
              {/if}
            </div>
            <Button
              loading={removing.has(passkey.id)}
              aria-label="Remove passkey {passkey.name}"
              onclick={() => void remove(passkey)}
            >
              Remove
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  </Loaded>
  {#if supported}
    <form class="add" onsubmit={add}>
      <TextField
        label="Passkey name"
        bind:value={name}
        placeholder="Passkey"
        description="Helps you tell your passkeys apart, such as “Phone”."
      />
      <div>
        <Button type="submit" loading={adding}>Add passkey</Button>
      </div>
    </form>
  {:else}
    <p class="muted">This browser cannot create passkeys.</p>
  {/if}
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
</section>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }

  h3,
  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }

  .warning {
    color: var(--warning);
  }

  .add {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 28rem;
  }

  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    gap: var(--space-1);
  }
</style>
