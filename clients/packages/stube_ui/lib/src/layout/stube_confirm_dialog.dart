import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';

/// A question before something happens: a title, a few words, Cancel and the action.
///
/// The words are in the normal body weight and keep their side padding at large text, where
/// `AlertDialog` on its own would shrink it to almost nothing. The dialog scrolls.
class StubeConfirmDialog extends StatelessWidget {
  /// Creates the question.
  const StubeConfirmDialog({
    required this.title,
    required this.body,
    required this.confirmLabel,
    required this.onConfirm,
    required this.onCancel,
    this.cancelLabel = 'Cancel',
    super.key,
  });

  /// The question.
  final String title;

  /// What happens; short paragraphs.
  final Widget body;

  /// What the button that goes on says.
  final String confirmLabel;

  /// What the button that leaves things says.
  final String cancelLabel;

  /// Goes on.
  final VoidCallback onConfirm;

  /// Leaves things as they are.
  final VoidCallback onCancel;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    // Padding inside the title and content is not scaled away with the text.
    return AlertDialog(
      scrollable: true,
      // At large text the screen's margin goes to the words, so a long word is not broken.
      insetPadding: MediaQuery.textScalerOf(context).scale(1) >= 1.5
          ? EdgeInsets.symmetric(
              horizontal: tokens.space4,
              vertical: tokens.space6,
            )
          : null,
      titlePadding: EdgeInsets.zero,
      title: Padding(
        padding: EdgeInsets.only(
          left: tokens.space6,
          top: tokens.space6,
          right: tokens.space6,
        ),
        child: Text(title),
      ),
      contentPadding: EdgeInsets.zero,
      content: Padding(
        padding: EdgeInsets.fromLTRB(
          tokens.space6,
          tokens.space4,
          tokens.space6,
          tokens.space4,
        ),
        child: DefaultTextStyle(style: theme.textTheme.bodyLarge!, child: body),
      ),
      actions: <Widget>[
        TextButton(onPressed: onCancel, child: Text(cancelLabel)),
        FilledButton(onPressed: onConfirm, child: Text(confirmLabel)),
      ],
    );
  }
}
