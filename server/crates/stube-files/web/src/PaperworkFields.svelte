<script lang="ts">
  import { Select, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import { type Draft, DIGITS, readAmount, showAmount } from "./paperwork.ts";
  import { paperworkTexts } from "./texts/paperwork.ts";

  let {
    draft = $bindable(),
    suggested,
    locale,
    disabled = false,
  }: {
    draft: Draft;
    /** What stood in the fields before anyone typed, each marked until it is changed. */
    suggested?: Draft | undefined;
    locale: string;
    disabled?: boolean;
  } = $props();

  const t = paperworkTexts().fields;
  const mark = (name: keyof Draft, unit = name): string | undefined =>
    suggested?.[name] &&
    draft[name] === suggested[name] &&
    draft[unit] === suggested[unit]
      ? t.suggested
      : undefined;

  // The one in use comes first, the others by their code, which a person can type.
  const names = untrack(
    () => new Intl.DisplayNames(locale, { type: "currency" }),
  );
  const first = untrack(() => draft.currency);
  const currencies = [
    first,
    ...[...DIGITS.keys()].filter((code) => code !== first).sort(),
  ].map((code) => ({
    value: code,
    label: `${code} · ${names.of(code) ?? code}`,
  }));

  /** No error while somebody is still typing. */
  let left = $state(false);
  const typed = $derived(draft.amount.trim());
  const amount = $derived(
    typed === "" ? undefined : readAmount(typed, draft.currency),
  );
  const error = $derived.by(() => {
    if (typed === "" || amount !== undefined || !left) return undefined;
    return t.noAmount(showAmount(8420, draft.currency, locale));
  });
  // 1.234 is a thousand for one person and one for another, so say how it was read.
  const reading = $derived(
    amount !== undefined && /\D\d{3}(?!\d)/.test(typed)
      ? t.readAs(showAmount(amount, draft.currency, locale))
      : undefined,
  );
</script>

<div class="fields">
  <TextField
    label={t.sender}
    maxlength={200}
    autocomplete="off"
    {disabled}
    description={mark("supplier")}
    bind:value={draft.supplier}
  />
  <TextField
    label={t.date}
    type="date"
    max="9999-12-31"
    {disabled}
    description={mark("date")}
    bind:value={draft.date}
  />
  <div class="amount">
    <TextField
      label={t.amount}
      inputmode="text"
      autocomplete="off"
      {disabled}
      {error}
      description={[mark("amount", "currency"), reading]
        .filter(Boolean)
        .join(". ") || undefined}
      bind:value={draft.amount}
      onfocus={() => {
        left = false;
      }}
      onblur={() => {
        left = true;
      }}
    />
    <Select
      label={t.currency}
      options={currencies}
      {disabled}
      bind:value={draft.currency}
    />
  </div>
</div>

<style>
  .fields {
    display: grid;
    gap: var(--space-3);
  }
  .amount {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr));
    align-items: start;
    gap: var(--space-3);
  }
</style>
