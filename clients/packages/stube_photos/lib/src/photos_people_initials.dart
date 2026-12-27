import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The first letters of up to three of [names] as small discs. The words
/// beside them name the people, so screen readers skip these.
class PhotosPeopleInitials extends StatelessWidget {
  /// Creates the discs for [names].
  const PhotosPeopleInitials(this.names, {super.key});

  /// The people; an empty name has no letter.
  final List<String> names;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    return ExcludeSemantics(
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: tokens.space1,
        children: [
          for (final name in names.where((name) => name.isNotEmpty).take(3))
            CircleAvatar(
              radius: tokens.space4,
              backgroundColor: scheme.primaryContainer,
              foregroundColor: scheme.onPrimaryContainer,
              child: Text(
                name.characters.first.toUpperCase(),
                textScaler: TextScaler.noScaling,
              ),
            ),
        ],
      ),
    );
  }
}
