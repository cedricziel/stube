import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// What is new in an album, as `AlbumWords.newWords` says it, on the accent colour.
class PhotosNewMark extends StatelessWidget {
  /// Creates the mark.
  const PhotosNewMark(this.label, {super.key});

  /// What is new.
  final String label;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return Container(
      padding: EdgeInsets.symmetric(horizontal: tokens.space2),
      decoration: ShapeDecoration(
        color: theme.colorScheme.primary,
        shape: const StadiumBorder(),
      ),
      child: Text(
        label,
        style: theme.textTheme.labelSmall?.copyWith(
          color: theme.colorScheme.onPrimary,
        ),
      ),
    );
  }
}

/// How many albums have something new, on a switch or a button; nothing when
/// none has. A screen reader hears "2 new".
class PhotosNewCount extends StatelessWidget {
  /// Creates the count.
  const PhotosNewCount(this.count, {super.key});

  /// How many albums.
  final int count;

  @override
  Widget build(BuildContext context) {
    if (count < 1) return const SizedBox.shrink();
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: EdgeInsetsDirectional.only(start: tokens.space2),
      child: Semantics(
        label: StubeTexts.ofScreen(context).countNew(count),
        excludeSemantics: true,
        child: PhotosNewMark('$count'),
      ),
    );
  }
}
