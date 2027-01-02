import 'package:material_ui/material_ui.dart';

import '../account/shown_address.dart';
import '../stube_icon.dart';
import '../theme/stube_theme.dart';
import '../theme/tokens.dart';

/// A message of a screen: an icon of the shared set and the words, so colour is never the only
/// thing that says what kind of message it is (mobile-apps design D6).
///
/// It takes no semantics decisions: the icon is decorative and the words are plain text. The
/// caller says how the message is read, for example as a live region when it appears, or not at
/// all when something else already carries it.
class StubeMessageBlock extends StatelessWidget {
  /// A message that tells the person something.
  const StubeMessageBlock.info({
    required this.message,
    this.address = false,
    super.key,
  }) : icon = 'info',
       isError = false,
       plain = true;

  /// A message that says something went wrong.
  const StubeMessageBlock.error({
    required this.message,
    this.plain = false,
    this.address = false,
    super.key,
  }) : icon = 'error',
       isError = true;

  /// The words.
  final String message;

  /// The icon name from the shared set.
  final String icon;

  /// Whether the message says something went wrong.
  final bool isError;

  /// Whether the words may name a server, so a long address breaks at its dots.
  final bool address;

  /// Whether the words are in the normal body weight, as information always is. An error is strong,
  /// except one of more than a sentence or two.
  final bool plain;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final color = isError
        ? theme.colorScheme.error
        : theme.colorScheme.onSurfaceVariant;
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        StubeIcon(icon, size: tokens.iconSm, color: color),
        SizedBox(width: tokens.space2),
        Expanded(child: _words(theme, color)),
      ],
    );
  }

  Widget _words(ThemeData theme, Color color) {
    final style =
        (plain ? theme.textTheme.bodyMedium! : theme.textTheme.bodyStrong)
            .copyWith(color: color);
    return address
        ? AddressText(message, style: style)
        : Text(message, style: style);
  }
}
