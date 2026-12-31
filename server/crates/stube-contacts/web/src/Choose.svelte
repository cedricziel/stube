<script lang="ts">
  import { RadioGroup, Select } from "@stube/ui";
  import { nameOf, type Book } from "./api.ts";
  import { texts } from "./texts/index.ts";

  let {
    places,
    value = $bindable(),
    disabled = false,
    about,
    onchange = () => undefined,
  }: {
    places: Book[];
    /** The ID of the address book. */
    value: string;
    disabled?: boolean;
    /** Says more about each, where there is room. */
    about?: (book: Book) => string;
    onchange?: (() => void) | undefined;
  } = $props();
  const options = $derived(
    places.map((book) => ({
      value: book.id,
      label: nameOf(book),
      disabled,
      ...(about && places.length < 3 ? { description: about(book) } : {}),
    })),
  );
</script>

<!-- A few can be read at a glance. Up to 22 would push the rest off the screen. -->
{#if places.length > 4}
  <Select
    label={texts().addressBook}
    {options}
    {disabled}
    bind:value
    {onchange}
  />
{:else}
  <RadioGroup legend={texts().addressBook} {options} bind:value {onchange} />
{/if}
