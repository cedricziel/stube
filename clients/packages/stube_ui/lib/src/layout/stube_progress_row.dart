import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// A task's progress: its label, how far it got and the bar (mobile-apps design D6).
///
/// The bar is one semantics node with the label and the percentage as its value, so a screen
/// reader announces "Backing up, 40%" and the visible text is not read twice. A task whose size
/// is not known ([total] null or zero) shows an indeterminate bar and no percentage, and a
/// screen reader says its label alone.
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

  /// The whole, or null (or zero) while the size is unknown.
  final int? total;

  /// A line under the bar, such as the current file's name.
  final String? detail;

  /// How far along the task is, from 0 to 1, or null while its size is unknown.
  double? get fraction {
    final whole = total;
    return whole == null || whole <= 0 ? null : (done / whole).clamp(0, 1);
  }

  /// The percentage a screen reader announces, or null while the size is unknown.
  String? get percentage {
    final share = fraction;
    return share == null ? null : '${(share * 100).round()}%';
  }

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
                      if (percentage != null) ...<Widget>[
                        SizedBox(width: tokens?.space2 ?? 0),
                        Text(percentage!, style: style.bodySmall),
                      ],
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
                      maxLines: 2,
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
