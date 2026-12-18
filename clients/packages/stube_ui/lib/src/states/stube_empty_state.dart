import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../theme/tokens.dart';

/// A screen with nothing in it yet: an icon in a soft tile, a title, an explanation and, when the
/// person can do something about it, one action (mobile-apps design D6).
class StubeEmptyState extends StatelessWidget {
  /// Creates the empty state.
  const StubeEmptyState({
    required this.title,
    this.icon = 'folder',
    this.description,
    this.action,
    super.key,
  });

  /// What is empty, in one line.
  final String title;

  /// The icon name from the shared set.
  final String icon;

  /// Why it is empty, and what will fill it.
  final String? description;

  /// The one thing the person can do, if anything.
  final Widget? action;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    final glyph = tokens?.space12 ?? 0;
    final content = Center(
      child: Padding(
        padding: EdgeInsets.all(tokens?.space6 ?? 0),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Container(
              width: glyph,
              height: glyph,
              decoration: BoxDecoration(
                color: scheme.primaryContainer,
                borderRadius: BorderRadius.circular(tokens?.radiusMd ?? 0),
              ),
              child: StubeIcon(
                icon,
                size: tokens?.iconLg,
                color: scheme.onPrimaryContainer,
              ),
            ),
            SizedBox(height: tokens?.space4 ?? 0),
            Text(title, style: style.titleMedium, textAlign: TextAlign.center),
            if (description != null) ...<Widget>[
              SizedBox(height: tokens?.space2 ?? 0),
              Text(
                description!,
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
                textAlign: TextAlign.center,
              ),
            ],
            if (action != null) ...<Widget>[
              SizedBox(height: tokens?.space4 ?? 0),
              action!,
            ],
          ],
        ),
      ),
    );
    // A short viewport or a large text scale scrolls the state instead of overflowing it.
    return LayoutBuilder(
      builder: (context, constraints) => constraints.hasBoundedHeight
          ? SingleChildScrollView(
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: constraints.maxHeight),
                child: content,
              ),
            )
          : content,
    );
  }
}
