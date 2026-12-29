<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, RadioGroup } from "@stube/ui";
  import { asProblem, call, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Me } from "./api.ts";
  import type { SettingsContext } from "./appearance.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  type Choice = "device" | "en" | "de" | "de-x-formal";
  const OPTIONS: { value: Choice; label: string; description?: string }[] = [
    {
      value: "device",
      label: "Same as this device",
      description: "Each device uses its own language.",
    },
    { value: "en", label: "English" },
    { value: "de", label: "Deutsch (du)" },
    { value: "de-x-formal", label: "Deutsch (Sie)" },
  ];

  let etag: string | null = null;
  let saved = $state<Choice>("device");
  let choice = $state<Choice>("device");
  let problem: ProblemError | null = $state(null);
  let saving = $state(false);
  /** Saved, but a window with unsaved work kept the page open. */
  let later = $state(false);

  /** A choice from a newer server shows as the device's language. */
  const known = (language: string | null): Choice =>
    OPTIONS.find((option) => option.value === language)?.value ?? "device";

  function show(me: Me, tag: string | null): void {
    saved = known(me.language);
    etag = tag;
  }

  async function load(): Promise<Me> {
    const reply = await call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal });
    show(reply.data, reply.etag);
    return reply.data;
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    saving = true;
    problem = null;
    later = false;
    try {
      const reply = await call<Me>(ctx.api, "PATCH", "/me", {
        body: { language: choice === "device" ? null : choice },
        headers: etag ? { "If-Match": etag } : {},
        signal: ctx.signal,
      });
      show(reply.data, reply.etag);
      later = !(await (ctx as SettingsContext).account?.restart());
    } catch (error) {
      problem = asProblem(error);
      // Changed elsewhere: take the new version, keep the choice, and let the person save again.
      if (problem.type === "urn:stube:problem:precondition-failed")
        await load().catch(() => undefined);
    } finally {
      saving = false;
    }
  }
</script>

<h2 class="type-title">Language</h2>
<p class="intro type-body">The language Stube uses for you on the web.</p>
<Loaded
  load={async () => {
    const me = await load();
    choice = saved;
    return me;
  }}
>
  <form class="form card" onsubmit={save}>
    <RadioGroup
      legend="Language"
      value={choice}
      options={OPTIONS}
      onchange={(value: Choice) => {
        choice = value;
      }}
    />
    <p class="note">
      The desktop is in German too. Settings, Admin and the apps are still in
      English, and follow with later updates.
    </p>
    {#if problem}
      <p class="error" role="alert">{formMessage(problem, [])}</p>
    {/if}
    <p class="note" role="status">
      {#if later}Saved. Stube uses it the next time you load the page.{/if}
    </p>
    <div>
      <Button
        type="submit"
        variant="primary"
        loading={saving}
        disabled={choice === saved}
      >
        Save
      </Button>
    </div>
  </form>
</Loaded>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }

  .note,
  .error {
    margin: 0;
  }

  .note {
    color: var(--ink-muted);
  }

  .note:empty {
    display: none;
  }

  .error {
    color: var(--danger);
  }
</style>
