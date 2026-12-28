import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// [child] with a count at its corner while [count] is above zero; from 100 on it reads "99+".
///
/// The number is drawn only: whoever shows the badge says the count in words.
class StubeCountBadge extends StatelessWidget {
  /// Badges [child] with [count].
  const StubeCountBadge({required this.count, required this.child, super.key});

  /// How many there are.
  final int count;

  /// What the count belongs to, such as an icon.
  final Widget child;

  /// The highest number shown as it is.
  static const max = 99;

  @override
  Widget build(BuildContext context) {
    if (count < 1) return child;
    final scheme = Theme.of(context).colorScheme;
    final tokens = Theme.of(context).extension<StubeTokens>();
    return Badge(
      label: Text(count > max ? '$max+' : '$count'),
      backgroundColor: scheme.primary,
      textColor: scheme.onPrimary,
      // Clear of the icon, which says where this goes.
      offset: Offset(tokens?.space3 ?? 0, -(tokens?.space2 ?? 0)),
      child: child,
    );
  }
}
