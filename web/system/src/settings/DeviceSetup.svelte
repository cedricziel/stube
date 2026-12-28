<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, explain, listAll } from "../api.ts";
  import AppChoices from "./AppChoices.svelte";
  import type { AppPassword } from "./api.ts";
  import { leaveFor } from "./leave.ts";
  import { deviceName, isApple, phoneAccount } from "./phone.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const apple = isApple();
  let open = $state(false);
  let name = $state("");
  /** The household's apps that a device can sync. */
  let apps: readonly string[] = $state([]);
  const chosen = new SvelteSet<string>();
  /** The account's app passwords, to find the device that is set up again. */
  let passwords: readonly AppPassword[] = $state([]);
  let busy = $state(false);
  let refusal: string | null = $state(null);

  /** The device's connections. Two made by hand open one app each. */
  const connected = $derived(
    passwords.filter(
      (p) =>
        p.household_id === ctx.session.householdId &&
        p.name.toLowerCase() === name.trim().toLowerCase() &&
        p.scopes.some((scope) => apps.includes(appOf(scope))),
    ),
  );
  /** Those that the new one ends: none that an app not chosen now still needs. */
  const replaced = $derived(
    connected.filter((p) => p.scopes.every((s) => chosen.has(appOf(s)))),
  );

  const appOf = (scope: string): string => scope.split(":")[0] ?? "";

  async function start(): Promise<void> {
    busy = true;
    refusal = null;
    try {
      const [modules, own] = await Promise.all([
        listAll<{
          id: string;
          enabled: boolean;
          protocols?: readonly string[];
        }>(ctx.api, "/household/modules", ctx.signal),
        listAll<AppPassword>(ctx.api, "/me/app-passwords", ctx.signal),
      ]);
      passwords = own;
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
            ...(replaced.length > 0
              ? { replaces: replaced.map((p) => p.id) }
              : {}),
          },
          signal: ctx.signal,
        },
      );
      // Still busy: a second link would end the one that is opening.
      if (open) leaveFor(data.url);
      else busy = false;
    } catch (error) {
      busy = false;
      const problem = asProblem(error);
      refusal =
        problem.errors.map((e) => e.detail).join(" ") || explain(problem);
    }
  }

  /** Starts over when the browser brings back the page it left for the setup page. */
  function returned(event: PageTransitionEvent): void {
    if (event.persisted) open = busy = false;
  }
</script>

<svelte:window onpageshow={returned} />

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
    <p>
      Use Safari. Other browsers may not offer to install the file. If you added
      Calendar or Contacts to this device by hand before, remove those accounts
      from it first. Otherwise you see everything twice.
    </p>
    <TextField
      label="Device name"
      description="You see it in the list of connected phones."
      bind:value={name}
      required
    />
    <AppChoices {apps} {chosen} />
    {#if replaced[0]}
      <p role="status">
        {replaced[0].name} is already connected. This setup replaces that connection
        once the device uses it. For another device, enter another name.
      </p>
    {/if}
    {#if connected.length > replaced.length}
      <p role="status">
        A connection called {name.trim()} opens an app that you did not choose here,
        so it stays. You can disconnect it in the list of connected phones.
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
      {replaced.length > 0 ? "Replace and continue" : "Continue"}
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
