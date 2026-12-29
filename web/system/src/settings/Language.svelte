<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button, RadioGroup } from "@stube/ui";
  import { apiClient, asProblem, formMessage } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Me } from "./api.ts";
  import type { SettingsContext } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  type Choice = "device" | "en" | "de" | "de-x-formal";
  const OPTIONS: { value: Choice; label: string; description?: string }[] = [
    {
      value: "device",
      label: t.language.device,
      description: t.language.deviceAdvice,
    },
    { value: "en", label: t.language.english },
    { value: "de", label: t.language.german },
    { value: "de-x-formal", label: t.language.formalGerman },
  ];

  let etag = "";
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
    etag = tag ?? "";
  }

  async function load(): Promise<Me> {
    const reply = await apiClient(ctx.api).GET("/api/v1/me", {
      signal: ctx.signal,
    });
    show(reply.data, reply.response.headers.get("ETag"));
    return reply.data;
  }

  async function save(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (saving) return;
    saving = true;
    problem = null;
    later = false;
    try {
      const reply = await apiClient(ctx.api).PATCH("/api/v1/me", {
        params: { header: { "If-Match": etag } },
        body: { language: choice === "device" ? null : choice },
        signal: ctx.signal,
      });
      show(reply.data, reply.response.headers.get("ETag"));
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

<h2 class="type-title">{t.settings.sections.language}</h2>
<p class="intro type-body">{t.language.intro}</p>
<Loaded
  load={async () => {
    const me = await load();
    choice = saved;
    return me;
  }}
>
  <form class="form card" onsubmit={save}>
    <RadioGroup
      legend={t.settings.sections.language}
      value={choice}
      options={OPTIONS}
      onchange={(value: Choice) => {
        choice = value;
      }}
    />
    <p class="note">
      {t.language.progress}
    </p>
    {#if problem}
      <p class="error" role="alert">{formMessage(problem, [])}</p>
    {/if}
    <p class="note" role="status">
      {#if later}{t.language.later}{/if}
    </p>
    <div>
      <Button
        type="submit"
        variant="primary"
        loading={saving}
        disabled={choice === saved}
      >
        {t.common.save}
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
