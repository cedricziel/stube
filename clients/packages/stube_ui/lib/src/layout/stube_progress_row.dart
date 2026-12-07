import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// A task's progress: its label, how far it got and the bar (mobile-apps design D6).
///
/// The bar is one semantics node with the label and the percentage as its value, so a screen
/// reader announces "Backing up, 40%" and the visible text is not read twice.
class StubeProgressRow extends StatelessWidget {
  /// Creates the row.
  const StubeProgressRow({
    required this.label,
    required this.done,
    required this.total,
    this.detail,
    super.key,
  });

  /// What is progressing.
  final String label;

  /// The part that is done.
  final int done;

  /// The whole.
  final int total;

  /// A line under the bar, such as the current file's name.
  final String? detail;

  /// How far along the task is, from 0 to 1.
  double get fraction => total <= 0 ? 0 : (done / total).clamp(0, 1);

  /// The percentage a screen reader announces.
  String get percentage => '${(fraction * 100).round()}%';

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return Semantics(
      label: label,
      value: percentage,
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: tokens?.space4 ?? 0,
          vertical: tokens?.space2 ?? 0,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            ExcludeSemantics(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Row(
                    children: <Widget>[
                      Expanded(child: Text(label, style: style.bodyMedium)),
                      Text(percentage, style: style.bodySmall),
                    ],
                  ),
                  SizedBox(height: tokens?.space1 ?? 0),
                  LinearProgressIndicator(value: fraction, minHeight: 4),
                  if (detail != null) ...<Widget>[
                    SizedBox(height: tokens?.space1 ?? 0),
                    Text(
                      detail!,
                      style: style.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
