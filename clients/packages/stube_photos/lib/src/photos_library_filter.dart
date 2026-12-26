import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// What of the Library is shown. The server does the filtering.
enum PhotosLibraryFilter {
  /// The whole Library.
  all('All', 'No photos yet'),

  /// Stills only.
  photos('Photos', 'No photos yet', kind: 'photo'),

  /// Videos only.
  videos('Videos', 'No videos yet', kind: 'video'),

  /// What this person marked as a favourite.
  favourites('Favourites', 'No favourites yet', view: 'favourites');

  const PhotosLibraryFilter(
    this.label,
    this.emptyTitle, {
    this.kind,
    this.view,
  });

  /// The chip's words.
  final String label;

  /// What an empty result says.
  final String emptyTitle;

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
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final scheme = theme.colorScheme;
    return SingleChildScrollView(
      // Without a key of its own, the grid below would restore this row's offset.
      key: const PageStorageKey('photos-library-filters'),
      scrollDirection: Axis.horizontal,
      padding: EdgeInsets.symmetric(horizontal: tokens.space5),
      child: Row(
        children: [
          for (final (i, filter) in PhotosLibraryFilter.values.indexed) ...[
            if (i > 0) SizedBox(width: tokens.space2),
            ChoiceChip(
              label: Text(filter.label),
              avatar: filter == PhotosLibraryFilter.favourites
                  ? const StubeIcon('favourite')
                  : null,
              selected: filter == selected,
              showCheckmark: false,
              // A slim pill; the tap target around it stays full size.
              shape: const StadiumBorder(),
              padding: EdgeInsets.symmetric(horizontal: tokens.space2),
              // The soft accent of the bar's chosen place.
              selectedColor: scheme.primaryContainer,
              labelStyle: theme.textTheme.labelLarge?.copyWith(
                color: filter == selected
                    ? scheme.onPrimaryContainer
                    : scheme.onSurface,
              ),
              materialTapTargetSize: MaterialTapTargetSize.padded,
              onSelected: onSelected == null
                  ? null
                  : (_) => onSelected!(filter),
            ),
          ],
        ],
      ),
    );
  }
}
