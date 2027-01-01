<script lang="ts">
  import type { Unsaved } from "@stube/kept";
  import type { MenuItem } from "@stube/ui";
  import { Button, Dialog, Initial, MenuButton } from "@stube/ui";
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
    onnotes,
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
    /** Opens Notes, which sends the text that only this device has; absent without Notes. */
    onnotes?: (() => void) | undefined;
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
  /** Set while the person is asked about text that a sign-out would delete. */
  let losing = $state<Unsaved>();

  async function askToSignOut(): Promise<void> {
    const found = await account.unsaved();
    if (found.here + found.elsewhere > 0) losing = found;
    else
      pending = {
        label: t.account.signOut,
        run: () => {
          signOut(false);
        },
      };
  }

  function signOut(forget: boolean): void {
    account.signOut({ forget }).catch(failed(t.account.signOutFailed));
  }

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
        void askToSignOut();
      },
    },
  ]);
</script>

{#snippet initial()}
  <Initial {name} />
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
  {const action = $derived(pending)}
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

{#if losing}
  {const { here, elsewhere } = $derived(losing)}
  <Dialog
    open
    title={t.account.question(t.account.signOut)}
    description={t.account.unsaved(here + elsewhere)}
    onclose={() => {
      losing = undefined;
    }}
  >
    {#if elsewhere}
      <p>{t.account.unsavedElsewhere(elsewhere)}</p>
    {/if}
    <p>{t.account.otherTabs}</p>
    <!-- Cancel is first, so that the dialog opens with the focus on it. -->
    {#snippet actions()}
      <Button
        onclick={() => {
          losing = undefined;
        }}
      >
        {t.common.cancel}
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          losing = undefined;
          signOut(true);
        }}
      >
        {t.account.signOutAndDelete}
      </Button>
      {#if here && onnotes}
        <Button
          variant="primary"
          onclick={() => {
            losing = undefined;
            onnotes();
          }}
        >
          {t.account.saveFirst}
        </Button>
      {/if}
    {/snippet}
  </Dialog>
{/if}

<style>
  p {
    margin: 0;
  }

  p + p {
    margin-block-start: var(--space-2);
  }
</style>
