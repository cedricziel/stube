import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../theme/tokens.dart';

/// How a toast looks and how a screen reader announces it.
enum StubeToastKind {
  /// Neutral information.
  info('Notice', 'info'),

  /// A completed action.
  success('Done', 'check'),

  /// A failure.
  error('Error', 'error');

  const StubeToastKind(this.spoken, this.icon);

  /// The word a screen reader says before the message, so the kind is not told by color alone.
  final String spoken;

  /// The icon of the shared set that shows the kind.
  final String icon;
}

/// Shows [message] as the app's one transient notice (mobile-apps design D6): a floating bar with
/// the kind's icon and a dismiss button. A newer toast replaces the one shown. A screen reader
/// announces "Error: message" without moving focus; an error stays eight seconds, the rest four.
///
/// [messenger] is the app's `ScaffoldMessengerState`, so a call from outside the widget tree (the
/// module bridge) works while any screen is open.
void showStubeToast(
  ScaffoldMessengerState messenger,
  String message, {
  StubeToastKind kind = StubeToastKind.info,
}) {
  messenger
    ..removeCurrentSnackBar()
    ..showSnackBar(
      SnackBar(
        behavior: SnackBarBehavior.floating,
        showCloseIcon: true,
        duration: Duration(seconds: kind == StubeToastKind.error ? 8 : 4),
        // Built where the snack bar shows, below the app's theme: the messenger sits above it.
        content: Builder(
          builder: (context) {
            final tokens = Theme.of(context).extension<StubeTokens>();
            final tint = Theme.of(context).colorScheme.onInverseSurface;
            return Semantics(
              liveRegion: true,
              label: '${kind.spoken}: $message',
              child: ExcludeSemantics(
                child: Row(
                  children: <Widget>[
                    StubeIcon(kind.icon, size: tokens?.iconSm, color: tint),
                    SizedBox(width: tokens?.space3 ?? 0),
                    Expanded(
                      child: Text(
                        message,
                        style: Theme.of(context).textTheme.bodyMedium
                            ?.copyWith(color: tint),
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
}
