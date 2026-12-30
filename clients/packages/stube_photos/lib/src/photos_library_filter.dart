import 'package:material_ui/material_ui.dart';

import 'photos_choice_pills.dart';
import 'texts/library_words.dart';

/// What of the Library is shown. The server does the filtering.
enum PhotosLibraryFilter {
  /// The whole Library.
  all(),

  /// Stills only.
  photos(kind: 'photo'),

  /// Videos only.
  videos(kind: 'video'),

  /// What this person marked as a favourite.
  favourites(view: 'favourites');

  const PhotosLibraryFilter({this.kind, this.view});

  /// The timeline's `kind` query.
  final String? kind;

  /// The timeline's `view` query.
  final String? view;
}

/// One chip for each filter, in a row that scrolls sideways when it does not fit.
class PhotosLibraryFilterChips extends StatelessWidget {
  /// Creates the row.
  const PhotosLibraryFilterChips({
    required this.selected,
    required this.onSelected,
    super.key,
  });

  /// The chip shown as chosen.
  final PhotosLibraryFilter selected;

  /// Null while the filter cannot change, such as during a selection.
  final ValueChanged<PhotosLibraryFilter>? onSelected;

  @override
  Widget build(BuildContext context) => PhotosChoicePills<PhotosLibraryFilter>(
    // Without a key of its own, the grid below would restore this row's offset.
    key: const PageStorageKey('photos-library-filters'),
    choices: PhotosLibraryFilter.values,
    selected: selected,
    label: LibraryWords.of(context).filter,
    icon: (filter) =>
        filter == PhotosLibraryFilter.favourites ? 'favourite' : null,
    onSelected: onSelected,
  );
}
