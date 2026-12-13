import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'touch_target.dart';

/// The step between knowing a server and being signed in to it: which server, why the person is
/// here, and the button that opens its sign-in (mobile-apps group 17).
///
/// The heading takes focus when the step appears, and [notice] is read out with it.
class SignInStep extends StatelessWidget {
  /// Creates the step for [server].
  const SignInStep({
    required this.server,
    required this.title,
    required this.onUseAnotherAddress,
    this.notice,
    this.onSignIn,
    this.signInHint,
    this.declineLabel,
    this.onDecline,
    this.busy = false,
    super.key,
  });

  /// The server the person signs in to.
  final Server server;

  /// The heading, for example "Connected to https://home.example.org".
  final String title;

  /// Why the person is here, in plain words; null when nothing needs saying.
  final String? notice;

  /// Opens the sign-in; null shows the button disabled, with [signInHint] under it.
  final VoidCallback? onSignIn;

  /// What to say under a disabled button.
  final String? signInHint;

  /// The text of a button that turns the step down, for example "Don't follow https://new"; no
  /// such button when null.
  final String? declineLabel;

  /// What that button does.
  final VoidCallback? onDecline;

  /// Whether a choice is being saved: the buttons that start another action wait until it is done.
  final bool busy;

  /// Leaves for the address screen.
  final VoidCallback onUseAnotherAddress;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final name = server.info.name.trim();
    final hint = signInHint;
    final notice = this.notice;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Focus(
          autofocus: true,
          child: Semantics(
            header: true,
            liveRegion: true,
            child: Text(title, style: text.titleLarge),
          ),
        ),
        if (name.isNotEmpty) ...<Widget>[
          SizedBox(height: tokens.space2),
          Text(name, style: text.bodyLarge),
        ],
        if (notice != null) ...<Widget>[
          SizedBox(height: tokens.space4),
          Semantics(
            liveRegion: true,
            child: Text(notice, style: text.bodyLarge),
          ),
        ],
        SizedBox(height: tokens.space6),
        FilledButton(
          onPressed: onSignIn,
          style: touchTarget(),
          child: const Text('Sign in'),
        ),
        if (hint != null) ...<Widget>[
          SizedBox(height: tokens.space2),
          Text(hint, style: text.bodyMedium),
        ],
        if (declineLabel case final label?) ...<Widget>[
          SizedBox(height: tokens.space4),
          TextButton(
            onPressed: busy ? null : onDecline,
            style: touchTarget(),
            child: Text(label),
          ),
        ],
        SizedBox(height: tokens.space4),
        TextButton(
          onPressed: busy ? null : onUseAnotherAddress,
          style: touchTarget(),
          child: const Text('Use a different address'),
        ),
      ],
    );
  }
}
