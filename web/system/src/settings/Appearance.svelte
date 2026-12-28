<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { RadioGroup } from "@stube/ui";
  import { untrack } from "svelte";
  import type { Appearance, SettingsContext } from "./appearance.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const access = untrack(() => (ctx as SettingsContext).appearance);
  let current = $state(access?.current());

  function choose(change: Partial<Appearance>): void {
    if (!access) return;
    access.set(change);
    current = access.current();
  }

  const SYSTEM = {
    value: "system",
    label: "System",
    description: "Follows this device's settings.",
  } as const;
</script>

<h2 class="type-title">Appearance</h2>
<p class="intro type-body">How Stube looks and moves on your desktop.</p>
{#if access && current}
  <div class="groups card">
    {#if !access.saved}
      <p class="note">
        Your desktop could not be loaded, so these choices last until you reload
        the page.
      </p>
    {/if}
    <RadioGroup
      legend="Theme"
      value={current.theme}
      options={[
        SYSTEM,
        { value: "light", label: "Light" },
        { value: "dark", label: "Dark" },
      ]}
      onchange={(theme: Appearance["theme"]) => {
        choose({ theme });
      }}
    />
    <RadioGroup
      legend="Contrast"
      value={current.contrast}
      options={[SYSTEM, { value: "more", label: "More contrast" }]}
      onchange={(contrast: Appearance["contrast"]) => {
        choose({ contrast });
      }}
    />
    <RadioGroup
      legend="Motion"
      value={current.motion}
      options={[
        SYSTEM,
        {
          value: "reduced",
          label: "Reduce motion",
          description: "Windows and menus fade instead of moving.",
        },
      ]}
      onchange={(motion: Appearance["motion"]) => {
        choose({ motion });
      }}
    />
    <RadioGroup
      legend="Dock position"
      value={current.dock}
      options={[
        { value: "bottom", label: "Bottom" },
        { value: "left", label: "Left" },
        { value: "right", label: "Right" },
      ]}
      onchange={(dock: Appearance["dock"]) => {
        choose({ dock });
      }}
    />
  </div>
{:else}
  <p class="note">Appearance can be changed in the Stube desktop.</p>
{/if}

<style>
  .groups {
    display: grid;
    gap: var(--space-5);
  }

  .note {
    margin: 0;
    color: var(--ink-muted);
  }
</style>
