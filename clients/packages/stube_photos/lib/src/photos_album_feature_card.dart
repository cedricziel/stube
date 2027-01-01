import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_new_mark.dart';
import 'photos_people_initials.dart';

/// One album large across the grid: its cover edge to edge, with who it is
/// shared with, the title and the count on a dark fade at the bottom.
///
/// A screen reader hears one button that reads the three lines.
class PhotosAlbumFeatureCard extends StatelessWidget {
  /// Creates the card; [onOpen] runs on a tap.
  const PhotosAlbumFeatureCard({
    required this.title,
    required this.sharedWith,
    required this.count,
    required this.onOpen,
    this.people = const [],
    this.newMark,
    this.cover,
    this.focusNode,
    super.key,
  });

  /// The card's height; large text makes it taller.
  static const height = 330.0;

  /// How far down the card its picture begins to darken.
  static const _darkensFrom = 0.45;

  /// The album's title.
  final String title;

  /// Who it is shared with, in words.
  final String sharedWith;

  /// How much it holds, in words.
  final String count;

  /// What is new in it, in words.
  final String? newMark;

  /// The names of those people, shown as round initials.
  final List<String> people;

  /// The cover picture, once the thumbnail path gave one.
  final ImageProvider? cover;

  /// Takes the focus back after the album closes.
  final FocusNode? focusNode;

  /// Opens the album.
  final VoidCallback onOpen;

  /// [shade] at each of [opacities] in turn, evenly spaced downwards.
  static BoxDecoration _fade(Color shade, List<double> opacities) =>
      BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            for (final opacity in opacities) shade.withValues(alpha: opacity),
          ],
        ),
      );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    // The same in Day and Evening: the words sit on the picture, not on the page.
    final ink = Color(tokens.colors.onMedia);
    final shade = Color(tokens.colors.media);
    final picture = cover;
    Widget words(String text, TextStyle? style) => Text(
      text,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
      style: style?.copyWith(color: ink),
    );
    return MergeSemantics(
      child: Semantics(
        button: true,
        child: ClipRRect(
          borderRadius: BorderRadius.circular(tokens.radiusLg),
          child: ColoredBox(
            color: theme.colorScheme.surfaceContainerLow,
            child: Stack(
              children: [
                if (picture != null)
                  Positioned.fill(
                    child: ExcludeSemantics(
                      child: Image(
                        image: picture,
                        fit: BoxFit.cover,
                        // A sharper picture takes over without a blank.
                        gaplessPlayback: true,
                        errorBuilder: (_, _, _) => const SizedBox.shrink(),
                      ),
                    ),
                  ),
                ConstrainedBox(
                  constraints: const BoxConstraints(
                    minHeight: height,
                    minWidth: double.infinity,
                  ),
                  child: Column(
                    mainAxisAlignment: MainAxisAlignment.end,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      // The words and the shade above them, which begins above the
                      // middle and higher when large text needs the room.
                      IntrinsicHeight(
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(
                            minHeight: height * (1 - _darkensFrom),
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              // It has a height of its own, so that large text
                              // never begins on its light end. Eased, so that no
                              // line shows where it meets the shade behind the words.
                              Expanded(
                                child: DecoratedBox(
                                  decoration: _fade(shade, const [
                                    0,
                                    0.11,
                                    0.35,
                                    0.59,
                                    0.7,
                                  ]),
                                  child: SizedBox(height: tokens.space10),
                                ),
                              ),
                              DecoratedBox(
                                // Dark enough to read on a white picture.
                                decoration: _fade(shade, const [0.7, 0.85]),
                                child: Padding(
                                  padding: EdgeInsets.only(
                                    left: tokens.space4,
                                    right: tokens.space4,
                                    bottom: tokens.space4,
                                  ),
                                  child: Row(
                                    crossAxisAlignment: CrossAxisAlignment.end,
                                    children: [
                                      Expanded(
                                        child: Column(
                                          crossAxisAlignment:
                                              CrossAxisAlignment.start,
                                          mainAxisSize: MainAxisSize.min,
                                          children: [
                                            words(
                                              sharedWith,
                                              theme.textTheme.bodySmall,
                                            ),
                                            words(
                                              title,
                                              theme.textTheme.headlineSmall,
                                            ),
                                            if (newMark case final mark?)
                                              PhotosNewMark(mark),
                                            words(
                                              count,
                                              theme.textTheme.bodySmall,
                                            ),
                                          ],
                                        ),
                                      ),
                                      // The words above name them already.
                                      PhotosPeopleInitials(
                                        people,
                                        onPicture: true,
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                Positioned.fill(
                  child: Material(
                    type: MaterialType.transparency,
                    child: InkWell(focusNode: focusNode, onTap: onOpen),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
