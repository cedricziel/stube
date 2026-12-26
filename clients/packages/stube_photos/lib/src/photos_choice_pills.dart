import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// One line of pills choosing what a tab shows, the chosen one in the bar's
/// soft accent. It scrolls where the line is too narrow.
class PhotosChoicePills<T> extends StatelessWidget {
  /// Creates the line.
  const PhotosChoicePills({
    required this.choices,
    required this.selected,
    required this.label,
    required this.onSelected,
    this.icon,
    super.key,
  });

  /// What can be chosen, in order.
  final List<T> choices;

  /// The pill shown as chosen.
  final T selected;

  /// The words on a choice.
  final String Function(T choice) label;

  /// The icon before the words, by its name in the shared set.
  final String? Function(T choice)? icon;

  /// Null while the choice cannot change.
  final ValueChanged<T>? onSelected;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final scheme = theme.colorScheme;
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      padding: EdgeInsets.symmetric(horizontal: tokens.space5),
      child: Row(
        children: [
          for (final (i, choice) in choices.indexed) ...[
            if (i > 0) SizedBox(width: tokens.space2),
            ChoiceChip(
              label: Text(label(choice)),
              avatar: switch (icon?.call(choice)) {
                final name? => StubeIcon(name),
                null => null,
              },
              selected: choice == selected,
              showCheckmark: false,
              // A slim pill; the tap target around it stays full size.
              shape: const StadiumBorder(),
              padding: EdgeInsets.symmetric(horizontal: tokens.space2),
              selectedColor: scheme.primaryContainer,
              labelStyle: theme.textTheme.labelLarge?.copyWith(
                color: choice == selected
                    ? scheme.onPrimaryContainer
                    : scheme.onSurface,
              ),
              materialTapTargetSize: MaterialTapTargetSize.padded,
              onSelected: onSelected == null
                  ? null
                  : (_) => onSelected!(choice),
            ),
          ],
        ],
      ),
    );
  }
}
