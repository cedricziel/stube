<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { RadioGroup } from "@stube/ui";
  import { untrack } from "svelte";
  import type { Appearance, SettingsContext } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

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
    label: t.appearance.system,
    description: t.appearance.systemAdvice,
  } as const;
</script>

<h2 class="type-title">{t.settings.sections.appearance}</h2>
<p class="intro type-body">{t.appearance.intro}</p>
{#if access && current}
  <div class="groups card">
    {#if !access.saved}
      <p class="note">
        {t.appearance.unsaved}
      </p>
    {/if}
    <RadioGroup
      legend={t.appearance.theme}
      value={current.theme}
      options={[
        SYSTEM,
        { value: "light", label: t.appearance.light },
        { value: "dark", label: t.appearance.dark },
      ]}
      onchange={(theme: Appearance["theme"]) => {
        choose({ theme });
      }}
    />
    <RadioGroup
      legend={t.appearance.contrast}
      value={current.contrast}
      options={[SYSTEM, { value: "more", label: t.appearance.moreContrast }]}
      onchange={(contrast: Appearance["contrast"]) => {
        choose({ contrast });
      }}
    />
    <RadioGroup
      legend={t.appearance.motion}
      value={current.motion}
      options={[
        SYSTEM,
        {
          value: "reduced",
          label: t.appearance.reduceMotion,
          description: t.appearance.reduceMotionAdvice,
        },
      ]}
      onchange={(motion: Appearance["motion"]) => {
        choose({ motion });
      }}
    />
    <RadioGroup
      legend={t.appearance.dock}
      value={current.dock}
      options={[
        { value: "bottom", label: t.appearance.bottom },
        { value: "left", label: t.appearance.left },
        { value: "right", label: t.appearance.right },
      ]}
      onchange={(dock: Appearance["dock"]) => {
        choose({ dock });
      }}
    />
  </div>
{:else}
  <p class="note">{t.appearance.elsewhere}</p>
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
