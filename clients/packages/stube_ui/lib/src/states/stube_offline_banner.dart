import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// "Offline, showing saved items": the banner a screen shows while requests fail with network
/// errors, with a retry when the caller has one (mobile-apps design D6).
///
/// The message is a live region, so a screen reader announces it when it appears.
class StubeOfflineBanner extends StatelessWidget {
  /// Creates the banner.
  const StubeOfflineBanner({this.onRetry, super.key});

  /// Runs the failed request again; without it the banner carries no button.
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final says = StubeTexts.ofScreen(context);
    final message = says.offlineSaved;
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return Semantics(
      liveRegion: true,
      label: message,
      child: Container(
        padding: EdgeInsets.symmetric(
          horizontal: tokens?.space4 ?? 0,
          vertical: tokens?.space2 ?? 0,
        ),
        color: scheme.secondaryContainer,
        child: Row(
          children: <Widget>[
            StubeIcon(
              'warning',
              size: tokens?.iconSm,
              color: scheme.onSecondaryContainer,
            ),
            SizedBox(width: tokens?.space2 ?? 0),
            Expanded(
              child: ExcludeSemantics(
                child: Text(
                  onRetry == null ? message : '$message.',
                  style: style.bodySmall?.copyWith(
                    color: scheme.onSecondaryContainer,
                  ),
                ),
              ),
            ),
            if (onRetry != null)
              TextButton(onPressed: onRetry, child: Text(says.retry)),
          ],
        ),
      ),
    );
  }
}
