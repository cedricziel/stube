import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The first letters of up to three of [names] as small discs. The words
/// beside them name the people, so screen readers skip these.
class PhotosPeopleInitials extends StatelessWidget {
  /// Creates the discs for [names].
  const PhotosPeopleInitials(this.names, {this.onPicture = false, super.key});

  /// The people; an empty name has no letter.
  final List<String> names;

  /// Whether the discs lie on a picture: light in Day and Evening, with a dark ring.
  final bool onPicture;

  static final _day = StubeTheme.light().colorScheme;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final letters = [
      for (final name in names.where((name) => name.isNotEmpty).take(3))
        name.characters.first.toUpperCase(),
    ];
    // An empty row would still count the spacing, as a width below nothing.
    if (letters.isEmpty) return const SizedBox.shrink();
    return ExcludeSemantics(
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: tokens.space1,
        children: [
          for (final letter in letters)
            _ringed(
              tokens,
              CircleAvatar(
                radius: tokens.space4,
                backgroundColor: (onPicture ? _day : scheme).primaryContainer,
                foregroundColor: (onPicture ? _day : scheme).onPrimaryContainer,
                child: Text(letter, textScaler: TextScaler.noScaling),
              ),
            ),
        ],
      ),
    );
  }

  Widget _ringed(StubeTokens tokens, Widget disc) {
    if (!onPicture) return disc;
    final width = tokens.space1 / 2;
    return DecoratedBox(
      decoration: ShapeDecoration(
        shape: CircleBorder(
          side: BorderSide(
            color: Color(tokens.colors.media).withValues(alpha: 0.5),
            width: width,
          ),
        ),
      ),
      child: Padding(padding: EdgeInsets.all(width), child: disc),
    );
  }
}
