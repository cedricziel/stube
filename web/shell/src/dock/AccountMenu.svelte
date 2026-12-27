<script lang="ts">
  import type { MenuItem } from "@stube/ui";
  import { Button, Dialog, MenuButton } from "@stube/ui";
  import type { Account, Household } from "../context/account.ts";
  import { errorMessage } from "../context/http.ts";
  import type { Toasts } from "../context/toasts.ts";

  let {
    account,
    name,
    household,
    toasts,
    onsettings,
    onshortcuts,
  }: {
    account: Account;
    /** The person's display name. */
    name: string;
    /** The household this session is bound to, shown until the list arrives. */
    household: { readonly id: string; readonly name: string };
    toasts: Toasts;
    /** Opens Settings; absent when the manifest does not list it. */
    onsettings?: (() => void) | undefined;
    /** Shows the keyboard shortcuts overview. */
    onshortcuts?: (() => void) | undefined;
  } = $props();

  let households: readonly Household[] | null = $state(null);

  $effect(() => {
    account.households().then(
      (list) => {
        households = list;
      },
      (error: unknown) => {
        // The menu still works with the bound household alone.
        console.error(error);
      },
    );
  });

  const failed = (what: string) => (error: unknown) => {
    toasts.show(`${what}: ${errorMessage(error)}`, { kind: "error" });
  };

  let pending = $state<{ label: string; run: () => void }>();

  const items: MenuItem[] = $derived([
    ...(households ?? [{ ...household, role: "", current: true }]).map(
      (h): MenuItem =>
        h.current
          ? {
              id: h.id,
              label: `${h.name} (current)`,
              icon: "check",
              disabled: true,
              onselect: () => undefined,
            }
          : {
              id: h.id,
              label: `Switch to ${h.name}`,
              icon: "household",
              onselect: () => {
                pending = {
                  label: `Switch to ${h.name}`,
                  run: () => {
                    account
                      .switchTo(h.id)
                      .catch(failed(`Could not switch to ${h.name}`));
                  },
                };
              },
            },
    ),
    ...(onsettings
      ? [
          {
            id: "settings",
            label: "Settings",
            icon: "settings" as const,
            onselect: onsettings,
          },
        ]
      : []),
    ...(onshortcuts
      ? [
          {
            id: "shortcuts",
            label: "Keyboard shortcuts",
            onselect: onshortcuts,
          },
        ]
      : []),
    {
      id: "sign-out",
      label: "Sign out",
      danger: true,
      onselect: () => {
        pending = {
          label: "Sign out",
          run: () => {
            account.signOut().catch(failed("Could not sign out"));
          },
        };
      },
    },
  ]);
</script>

{#snippet initial()}
  <span class="initial" aria-hidden="true">
    {String.fromCodePoint(name.trim().codePointAt(0) ?? 63).toLocaleUpperCase()}
  </span>
{/snippet}
<MenuButton
  label="Account: {name}"
  icon="user"
  face={name.trim() ? initial : undefined}
  size="lg"
  {items}
/>

{#if pending}
  {@const action = pending}
  <Dialog
    open
    title="{action.label}?"
    description="Other Stube tabs in this browser will restart. Save any unsaved work in those tabs before continuing."
    onclose={() => {
      pending = undefined;
    }}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          pending = undefined;
        }}
      >
        Cancel
      </Button>
      <Button
        variant="primary"
        onclick={() => {
          action.run();
          pending = undefined;
        }}
      >
        {action.label}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .initial {
    display: inline-grid;
    place-items: center;
    inline-size: var(--space-8);
    block-size: var(--space-8);
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-label);
  }
</style>
