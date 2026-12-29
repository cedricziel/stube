<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { apiClient, asProblem, describe, explain } from "../../api.ts";
  import { dateTime } from "../../format.ts";
  import Loaded from "../../Loaded.svelte";
  import {
    createPasskey,
    passkeysSupported,
    type CreationOptionsJson,
  } from "./webauthn.ts";
  import { texts } from "../../texts/index.ts";

  const t = texts();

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
  /** The last refused registration; the name field shows its `/name` error. */
  let problem: ProblemError | null = $state(null);
  /** The passkey whose removal waits for confirmation. */
  let confirming: Passkey | null = $state(null);

  /** What the alert says about a refused registration, beyond the name field. */
  function refused(error: unknown): string | null {
    if (error instanceof DOMException && error.name === "InvalidStateError")
      return t.passkeys.exists;
    const p = asProblem(error);
    problem = p;
    if (p.errors.length === 0) return describe(p);
    const other = p.errors.filter((e) => e.pointer !== "/name");
    return other.length > 0 ? other.map((e) => e.detail).join(" ") : null;
  }

  async function load(): Promise<void> {
    const { data } = await apiClient(ctx.api).GET("/api/v1/me/passkeys", {
      signal: ctx.signal,
    });
    passkeys = data.items;
  }

  async function add(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (adding) return;
    adding = true;
    failure = null;
    problem = null;
    const label = name.trim() || t.passkeys.unnamed;
    try {
      const { data: start } = await apiClient(ctx.api).POST(
        "/api/v1/me/passkeys/registration",
        { signal: ctx.signal },
      );
      const credential = await createPasskey(
        start.options["publicKey"] as CreationOptionsJson,
        ctx.signal,
      );
      if (!credential) {
        failure = t.passkeys.notAdded;
        return;
      }
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/me/passkeys/registration/finish",
        {
          body: {
            ceremony: start.ceremony,
            name: label,
            credential: { ...credential },
          },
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
      ctx.toast(t.passkeys.added);
    } catch (error) {
      failure = refused(error);
    } finally {
      adding = false;
    }
  }

  async function remove(passkey: Passkey): Promise<void> {
    if (removing.has(passkey.id)) return;
    removing.add(passkey.id);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/me/passkeys/{id}", {
        params: { path: { id: passkey.id } },
        signal: ctx.signal,
      });
      passkeys = passkeys.filter((p) => p.id !== passkey.id);
      ctx.toast(t.passkeys.removed(passkey.name));
    } catch (error) {
      failure = explain(error);
    } finally {
      removing.delete(passkey.id);
    }
  }
</script>

<section class="card" aria-labelledby="passkeys-heading">
  <h3 id="passkeys-heading" class="type-heading">{t.passkeys.title}</h3>
  <Loaded {load}>
    {#if passkeys.length === 0}
      <p class="muted">{t.passkeys.none}</p>
    {:else}
      <ul class="list">
        {#each passkeys as passkey (passkey.id)}
          <li class="row">
            <div class="text">
              <span class="type-body-strong">{passkey.name}</span>
              <span class="type-meta muted">
                {[
                  t.passkeys.addedAt(dateTime(ctx.session, passkey.created_at)),
                  passkey.last_used_at &&
                    t.access.lastUsed(
                      dateTime(ctx.session, passkey.last_used_at),
                    ),
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              {#if passkey.possibly_cloned}
                <span class="type-meta warning">
                  {t.passkeys.maybeCopied}
                </span>
              {/if}
            </div>
            <Button
              loading={removing.has(passkey.id)}
              aria-label={t.passkeys.removeOne(passkey.name)}
              onclick={() => {
                confirming = passkey;
              }}
            >
              {t.passkeys.remove}
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  </Loaded>
  {#if supported}
    <form class="add" onsubmit={add}>
      <TextField
        label={t.passkeys.name}
        bind:value={name}
        pointer="/name"
        {problem}
        placeholder={t.passkeys.unnamed}
        description={t.passkeys.nameAdvice}
      />
      <div>
        <Button type="submit" loading={adding}>{t.passkeys.add}</Button>
      </div>
    </form>
  {:else}
    <p class="muted">{t.passkeys.unsupported}</p>
  {/if}
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
</section>

<Dialog
  bind:open={
    () => confirming !== null,
    (open) => {
      if (!open) confirming = null;
    }
  }
  title={t.passkeys.removeQuestion(confirming?.name ?? "")}
  description={t.passkeys.removeEffect}
>
  {#snippet actions()}
    <Button
      onclick={() => {
        confirming = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button
      variant="danger"
      onclick={() => {
        const passkey = confirming;
        confirming = null;
        if (passkey) void remove(passkey);
      }}
    >
      {t.passkeys.remove}
    </Button>
  {/snippet}
</Dialog>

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
