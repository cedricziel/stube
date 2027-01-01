<script lang="ts">
  import { TextField } from "@stube/ui";
  import { texts } from "./texts/index.ts";

  let {
    value = $bindable(),
    error,
    disabled = false,
  }: {
    value: string;
    error?: string | undefined;
    disabled?: boolean;
  } = $props();

  const t = texts().subscription;
</script>

<TextField
  label={t.address}
  description={t.addressNote}
  bind:value
  type="text"
  inputmode="url"
  autocomplete="off"
  autocapitalize="off"
  spellcheck="false"
  {error}
  {disabled}
/>
