import 'package:material_ui/material_ui.dart';

import '../texts/stube_texts.dart';
import 'stube_message_block.dart';

/// Above content that stays although reading it again failed, with a way to ask again.
///
/// The message is a live region, so a screen reader announces it when it appears.
class StubeStaleNotice extends StatelessWidget {
  /// Creates the notice.
  const StubeStaleNotice({required this.onRetry, this.message, super.key});

  /// Reads again.
  final VoidCallback onRetry;

  /// What did not arrive; without it, that what is shown may be out of date.
  final String? message;

  @override
  Widget build(BuildContext context) {
    final says = StubeTexts.ofScreen(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        Semantics(
          liveRegion: true,
          child: StubeMessageBlock.error(message: message ?? says.notRefreshed),
        ),
        TextButton(onPressed: onRetry, child: Text(says.retry)),
      ],
    );
  }
}
