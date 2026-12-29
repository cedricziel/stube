<script lang="ts">
  import type { MenuItem } from "@stube/ui";
  import { Button, Dialog, MenuButton } from "@stube/ui";
  import type { Account, Household } from "../context/account.ts";
  import { errorMessage } from "../context/http.ts";
  import type { Toasts } from "../context/toasts.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    account,
    name,
    household,
    toasts,
    onsettings,
    onshortcuts,
    captioned = false,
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
    /** Names the button under its icon, as on a phone's bar. */
    captioned?: boolean;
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
              label: t.account.current(h.name),
              icon: "check",
              disabled: true,
              onselect: () => undefined,
            }
          : {
              id: h.id,
              label: t.account.switchTo(h.name),
              icon: "household",
              onselect: () => {
                pending = {
                  label: t.account.switchTo(h.name),
                  run: () => {
                    account
                      .switchTo(h.id)
                      .catch(failed(t.account.switchFailed(h.name)));
                  },
                };
              },
            },
    ),
    ...(onsettings
      ? [
          {
            id: "settings",
            label: t.systemApps.settings,
            icon: "settings" as const,
            onselect: onsettings,
          },
        ]
      : []),
    ...(onshortcuts
      ? [
          {
            id: "shortcuts",
            label: t.shortcuts.title,
            onselect: onshortcuts,
          },
        ]
      : []),
    {
      id: "sign-out",
      label: t.account.signOut,
      danger: true,
      onselect: () => {
        pending = {
          label: t.account.signOut,
          run: () => {
            account.signOut().catch(failed(t.account.signOutFailed));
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
  label={t.account.menu(name)}
  icon="user"
  face={name.trim() ? initial : undefined}
  size="lg"
  caption={captioned ? t.account.short : undefined}
  {items}
/>

{#if pending}
  {@const action = pending}
  <Dialog
    open
    title={t.account.question(action.label)}
    description={t.account.otherTabs}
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
        {t.common.cancel}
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
