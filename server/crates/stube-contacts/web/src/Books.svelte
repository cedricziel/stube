<script lang="ts">
  import { Checkbox, MenuButton, type MenuItem } from "@stube/ui";
  import { isMine, nameOf, type Book } from "./api.ts";

  let {
    places,
    hidden,
    show,
    actions,
  }: {
    places: Book[];
    /** The IDs of those that this person does not want to see. */
    hidden: string[];
    show: (book: Book, shown: boolean) => void;
    /** What can be done with one, each with a button of its own. */
    actions?: (book: Book) => MenuItem[];
  } = $props();
</script>

<div
  class="books"
  class:managed={actions}
  role="group"
  aria-label="Address books to show"
>
  {#each places as book (book.id)}
    <div class="book" data-book={book.id}>
      <span class="name">
        <Checkbox
          label={nameOf(book)}
          {...actions
            ? {
                description: isMine(book)
                  ? "Only you"
                  : "Everyone in your household except guests",
              }
            : {}}
          bind:checked={
            () => !hidden.includes(book.id),
            (shown) => {
              show(book, shown);
            }
          }
        />
      </span>
      {#if actions}
        <MenuButton
          label={`More for ${nameOf(book)}`}
          icon="more"
          variant="quiet"
          items={actions(book)}
        />
      {/if}
    </div>
  {/each}
</div>

<style>
  .books {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }
  .managed {
    display: grid;
  }
  .book {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
  }
  .name {
    flex: 1;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
</style>
