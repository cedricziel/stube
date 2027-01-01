<script lang="ts">
  import { Checkbox, MenuButton, type MenuItem } from "@stube/ui";
  import { nameOf, ofOther, ownerless, people, type Book } from "./api.ts";
  import { texts } from "./texts/index.ts";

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
  const t = texts().books;
  function about(book: Book) {
    if (ownerless(book)) return t.left(book.can_change);
    if (ofOther(book)) return t.from(book.whose, book.can_change);
    if (book.seen_by === "you") return t.you;
    return book.seen_by === "people" ? t.people(people(book)) : t.household;
  }
</script>

<div class={["books", { managed: actions }]} role="group" aria-label={t.label}>
  {#each places as book (book.id)}
    <div class="book" data-book={book.id}>
      <span class="name">
        <Checkbox
          label={nameOf(book)}
          {...actions ? { description: about(book) } : {}}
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
          label={t.more(nameOf(book))}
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
