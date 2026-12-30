-- Ordinary links to notes, such as `[the recipe](Recipes/Bread.md)`, so that a rename finds
-- them. `text` is then the path as it is meant, without `%20` and without a heading.
-- Rollback: delete the rows of the kind `address`, put the old CHECK back and run the previous
-- binary, which reads no such row.
ALTER TABLE note_marks DROP CONSTRAINT note_marks_kind_check;
ALTER TABLE note_marks ADD CONSTRAINT note_marks_kind_check
  CHECK (kind IN ('link', 'embed', 'tag', 'address'));
