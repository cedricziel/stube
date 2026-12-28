<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, explain, listAll } from "../api.ts";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword } from "./api.ts";
  import { leaveFor } from "./leave.ts";
  import { deviceName, isApple, phoneAccount } from "./phone.ts";

  let {
    ctx,
    passwords,
  }: {
    ctx: ModuleContext;
    /** The account's app passwords, to find the device that is set up again. */
    passwords: readonly AppPassword[];
  } = $props();

  const apple = isApple();
  let open = $state(false);
  let name = $state("");
  /** The household's apps that a device can sync. */
  let apps: readonly string[] = $state([]);
  const chosen = new SvelteSet<string>();
  let busy = $state(false);
  let refusal: string | null = $state(null);

  /** The connection of this device that the new one ends: only ever one for these apps. */
  const replaced = $derived(
    passwords
      .filter(
        (p) =>
          p.household_id === ctx.session.householdId &&
          p.name.toLowerCase() === name.trim().toLowerCase() &&
          p.scopes.every((scope) => apps.includes(scope.split(":")[0] ?? "")),
      )
      .at(-1),
  );

  async function start(): Promise<void> {
    busy = true;
    refusal = null;
    try {
      const modules = await listAll<{
        id: string;
        enabled: boolean;
        protocols?: readonly string[];
      }>(ctx.api, "/household/modules", ctx.signal);
      apps = modules
        .filter((m) => m.enabled && phoneAccount(m.protocols ?? []))
        .map((m) => m.id);
      chosen.clear();
      for (const app of apps) chosen.add(app);
      name = deviceName();
      open = true;
    } catch (error) {
      refusal = explain(error);
    } finally {
      busy = false;
    }
  }

  async function create(): Promise<void> {
    busy = true;
    refusal = null;
    try {
      const { data } = await call<{ url: string }>(
        ctx.api,
        "POST",
        "/me/device-setups",
        {
          body: {
            name: name.trim(),
            apps: apps.filter((app) => chosen.has(app)),
            ...(replaced ? { replaces: replaced.id } : {}),
          },
          signal: ctx.signal,
        },
      );
      if (open) leaveFor(data.url);
    } catch (error) {
      const problem = asProblem(error);
      refusal =
        problem.errors.map((e) => e.detail).join(" ") || explain(problem);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet refused()}
  {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
{/snippet}

{#if apple}
  <p>
    Adds the household’s calendar and contacts to the apps that are already on
    this device. You type no address and no password. Photos and Files have
    their own Stube apps.
  </p>
  <div>
    <Button variant="primary" loading={busy && !open} onclick={start}>
      Set up this device
    </Button>
  </div>
  {#if !open}{@render refused()}{/if}
{:else}
  <p>
    On an iPhone, iPad or Mac, open this page there and choose <b>
      Set up this device
    </b>. You then type no address and no password.
  </p>
{/if}

<Dialog
  bind:open
  title="Set up this device"
  description="The next page gives you a file for this device and shows how to install it."
  locked={busy}
>
  <div class="form">
    <TextField
      label="Device name"
      description="You see it in the list of connected phones."
      bind:value={name}
      required
    />
    <AppChoices {apps} {chosen} />
    {#if replaced}
      <p role="status">
        {replaced.name} is already connected. This setup replaces that connection
        once the device uses it. For another device, enter another name.
      </p>
    {/if}
    {@render refused()}
  </div>
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        open = false;
        refusal = null;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="primary"
      loading={busy}
      disabled={name.trim() === "" || chosen.size === 0}
      onclick={create}
    >
      {replaced ? "Replace and continue" : "Continue"}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
  }

  .form {
    display: grid;
    gap: var(--space-4);
  }

  .error {
    color: var(--danger);
  }
</style>
