import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import '../layout/stube_action_page.dart';
import '../states/stube_message_block.dart';
import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';
import 'found_server_scope.dart';
import 'shown_address.dart';

/// The step between knowing a server and being signed in to it: which server, why the person is
/// here, and the button that opens its sign-in (mobile-apps group 17).
///
/// The heading takes focus when the step appears, and [notice] is read out with it. Right after
/// the server was checked, on the connect screen, a row shows it as found and takes the focus.
class SignInStep extends StatelessWidget {
  /// Creates the step for [server].
  const SignInStep({
    required this.server,
    required this.title,
    required this.onSignIn,
    this.notice,
    this.signInFocus,
    this.declineLabel,
    this.onDecline,
    this.busy = false,
    this.onUseAnotherAddress,
    super.key,
  });

  /// The server the person signs in to.
  final Server server;

  /// The heading, for example "Sign in to home.example.org".
  final String title;

  /// Why the person is here, in plain words; null when nothing needs saying.
  final String? notice;

  /// Opens the sign-in; null shows the button disabled while something is in flight.
  final VoidCallback? onSignIn;

  /// The focus of the Sign in button, so a caller can put it back there after an attempt.
  final FocusNode? signInFocus;

  /// The text of a button that turns the step down, for example "Don't follow https://new"; no
  /// such button when null.
  final String? declineLabel;

  /// What that button does.
  final VoidCallback? onDecline;

  /// Whether a choice is being saved: the buttons that start another action wait until it is done.
  final bool busy;

  /// Leaves for the address screen.
  final VoidCallback? onUseAnotherAddress;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = server.info.name.trim();
    final notice = this.notice;
    final found = FoundServerScope.of(context);
    final says = StubeTexts.of(context);
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Focus(
            autofocus: !found,
            canRequestFocus: !found,
            child: Semantics(
              header: true,
              liveRegion: !found,
              child: AddressText(title, style: text.titleLarge),
            ),
          ),
          if (found) ...<Widget>[
            SizedBox(height: tokens.space6),
            _FoundRow(address: shownAddress(server.origin)),
          ] else if (name.isNotEmpty) ...<Widget>[
            SizedBox(height: tokens.space2),
            Text(name, style: text.bodyLarge),
          ],
          if (notice != null) ...<Widget>[
            SizedBox(height: tokens.space4),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.info(message: notice, address: true),
            ),
          ],
        ],
      ),
      actions: <Widget>[
        FilledButton(
          focusNode: signInFocus,
          onPressed: onSignIn,
          child: Text(found ? says.signInWithBrowser : says.signIn),
        ),
        if (found)
          Text(
            says.signInOpensBrowser,
            style: text.bodySmall?.copyWith(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
            textAlign: TextAlign.center,
          ),
        if (declineLabel case final label?)
          TextButton(
            onPressed: busy ? null : onDecline,
            child: AddressText(label, textAlign: TextAlign.center),
          ),
        if (onUseAnotherAddress case final leave?)
          TextButton(
            onPressed: busy ? null : leave,
            child: Text(says.useDifferentAddress),
          ),
      ],
    );
  }
}

/// The found server: house mark, address and "Found", read and focused as one.
class _FoundRow extends StatelessWidget {
  const _FoundRow({required this.address});

  final String address;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return MergeSemantics(
      child: Focus(
        autofocus: true,
        child: Semantics(
          liveRegion: true,
          child: Card(
            margin: EdgeInsets.zero,
            child: Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: Row(
                children: <Widget>[
                  const StubeIcon('household'),
                  SizedBox(width: tokens.space3),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        AddressText(address, style: theme.textTheme.bodyLarge),
                        SizedBox(height: tokens.space1),
                        Row(
                          children: <Widget>[
                            StubeIcon(
                              'check',
                              color: theme.colorScheme.primary,
                            ),
                            SizedBox(width: tokens.space1),
                            Flexible(
                              child: Text(
                                StubeTexts.of(context).found,
                                style: theme.textTheme.bodyMedium?.copyWith(
                                  color: theme.colorScheme.primary,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
