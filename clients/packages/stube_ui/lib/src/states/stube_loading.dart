import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// A short wait: a spinner with a label that screen readers announce (mobile-apps design D6).
class StubeLoading extends StatelessWidget {
  /// Creates the state; [label] says what is loading, in the language of the screen.
  const StubeLoading({required this.label, super.key});

  /// What the person is waiting for.
  final String label;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return Semantics(
      liveRegion: true,
      label: label,
      child: Center(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            SizedBox.square(
              dimension: tokens?.iconLg ?? 0,
              child: const CircularProgressIndicator(strokeWidth: 2),
            ),
            SizedBox(height: tokens?.space2 ?? 0),
            ExcludeSemantics(
              child: Text(
                label,
                style: style.bodyMedium?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
                textAlign: TextAlign.center,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
