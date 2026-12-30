import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// What an album says is new, in the web's words: "New" for one never opened,
/// else how many photos others added. Null when nothing is, or for a server
/// that does not say.
String? albumNewMark(PhotosAlbumSummary album) {
  return newWords(
    neverOpened: album.neverOpened ?? false,
    count: album.newCount ?? 0,
  );
}

/// "New" for an album never opened, else how many photos are new; null when
/// none is.
String? newWords({required bool neverOpened, required int count}) {
  if (neverOpened) return 'New';
  if (count < 1) return null;
  return '${count > 99 ? '99+' : count} new';
}

/// [albumNewMark]'s words on the accent colour.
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
