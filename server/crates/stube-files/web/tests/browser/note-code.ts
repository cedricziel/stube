/**
 * What opening a note loads. A test imports this so that its waits do not include the first load
 * of the code, which on a busy machine takes longer than `findBy` waits.
 */
import "../../src/NoteView.svelte";
import "../../src/note-heading.ts";
import "../../src/note-save.ts";
import "../../src/note-tick.ts";
import "../../src/notes/NotePane.svelte";
import "../../src/notes/Notes.svelte";
import "../../src/notes/desk.ts";
import "../../src/texts/note-en.ts";
import "../../src/write/Writer.svelte";
