<script lang="ts">
  import { Button, Select } from "@stube/ui";
  import { tick } from "svelte";
  import type { Calendar } from "./api.ts";
  import type { Draft, Problems } from "./form.ts";
  import { inWords, MOST, offered, type DraftReminder } from "./reminders.ts";

  let {
    draft = $bindable(),
    problems,
    locked,
    locale,
    place,
    own,
  }: {
    draft: Draft;
    problems: Problems;
    locked: boolean;
    locale: string;
    /** The calendar that the event is in or goes to. */
    place: Calendar | undefined;
    /** So many days have their own reminders, which a change here leaves alone. */
    own: number;
  } = $props();

  const lines = $derived(draft.reminders);
  let group = $state<HTMLElement>();

  const value = (minutes: number | null | undefined) =>
    minutes === undefined ? "none" : String(minutes);
  /** The usual times, and the one that this line has or had. */
  function options({ was, minutes }: DraftReminder) {
    const usual = offered[draft.allDay ? "allDay" : "timed"];
    const more = [was, minutes].filter(
      (one) => one !== undefined && (one === null || !usual.includes(one)),
    );
    return [
      { value: "none", label: "No reminder" },
      ...[...new Set([...more, ...usual])].map((one) => ({
        value: value(one),
        label: inWords(one ?? null, draft.allDay, locale),
      })),
    ];
  }
  function choose(n: number, chosen: string | undefined) {
    draft.reminders = lines.map((line, at) => {
      if (at !== n) return line;
      const { minutes: _, ...rest } = line;
      if (chosen === undefined || chosen === "none") return rest;
      return { ...rest, minutes: chosen === "null" ? null : Number(chosen) };
    });
  }
  async function add() {
    draft.reminders = [...lines, {}];
    await tick();
    const fields = group?.querySelectorAll<HTMLElement>("[role=combobox]");
    fields?.[fields.length - 1]?.focus();
  }
</script>

<div class="reminders" role="group" aria-label="Reminders" bind:this={group}>
  {#each lines as line, n (n)}
    <Select
      label={n ? `Reminder ${String(n + 1)}` : "Reminder"}
      options={options(line)}
      disabled={locked}
      bind:value={() => value(line.minutes), (chosen) => {
          choose(n, chosen);
        }}
      error={problems.reminders?.[n]}
    />
  {/each}
  {#if lines.length < MOST && lines.every(({ minutes }) => minutes !== undefined)}
    <div>
      <Button size="sm" disabled={locked} onclick={add}>
        Add another reminder
      </Button>
    </div>
  {/if}
  <div class="about" aria-live="polite">
    {#if lines.some(({ minutes }) => minutes !== undefined)}
      <p>
        Rings on phones and computers that have this calendar{place?.seen_by ===
        "you"
          ? ""
          : ", for everyone who has it"}. Stube itself does not ring.
      </p>
    {/if}
    {#if own}
      <p>
        {own === 1
          ? "1 day was changed on its own. It keeps its own reminders."
          : `${String(own)} days were changed one by one. They keep their own reminders.`}
      </p>
    {/if}
  </div>
</div>

<style>
  .reminders,
  .about {
    display: grid;
    gap: var(--space-2);
  }
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
