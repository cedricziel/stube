import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import 'sign_in_step.dart';

/// What Photos asks the server for when it signs in: its own claimed callback and the scopes of
/// the modules it shows.
const photosOAuthApp = OAuthApp(
  callbackPath: '/oauth/app-callback/photos',
  modules: ['photos', 'files'],
);

/// The sign-in step with its behaviour: opens the server's sign-in in the platform browser and
/// keeps the sign-in through [AccountSessions.adopt] (mobile-apps group 17).
///
/// Nothing is stored unless the whole sign-in checks out. A browser that was closed changes
/// nothing; any other failure says so in one plain line and leaves the button to try again.
class SignInPanel extends StatefulWidget {
  /// Creates the panel for [server].
  const SignInPanel({
    required this.server,
    required this.title,
    required this.sessions,
    required this.browser,
    required this.httpClient,
    required this.onSignedIn,
    required this.onUseAnotherAddress,
    this.notice,
    this.busy = false,
    this.declineLabel,
    this.onDecline,
    super.key,
  });

  /// The server the person signs in to.
  final Server server;

  /// The heading of the step.
  final String title;

  /// Why the person is here; replaced by the outcome of an attempt.
  final String? notice;

  /// Keeps the sign-in once the browser is done.
  final AccountSessions sessions;

  /// Opens the server's sign-in page.
  final BrowserAuthenticator browser;

  /// The client the token request goes through.
  final http.Client httpClient;

  /// Whether something else on the page is in flight, so no sign-in starts.
  final bool busy;

  /// Called with the session once it is stored.
  final void Function(AccountSession session) onSignedIn;

  /// The text of a button that turns the step down; none when null.
  final String? declineLabel;

  /// What that button does.
  final VoidCallback? onDecline;

  /// Leaves for the address screen.
  final VoidCallback onUseAnotherAddress;

  @override
  State<SignInPanel> createState() => _SignInPanelState();
}

class _SignInPanelState extends State<SignInPanel> {
  static const _failed = "Sign-in didn't finish. Try again.";

  /// What the last attempt said; the page's own notice shows until an attempt fails.
  String? _failure;

  Future<void> _signIn() async {
    if (widget.busy) {
      return;
    }
    _failure = null;
    final client = OAuthClient(
      server: widget.server,
      app: photosOAuthApp,
      browser: widget.browser,
      httpClient: widget.httpClient,
    );
    String? failure;
    AccountSession? signedIn;
    try {
      switch (await client.signIn()) {
        case final SignInSucceeded done:
          switch (await widget.sessions.adopt(widget.server, done)) {
            case SessionAdopted(:final session):
              signedIn = session;
            case AdoptFailed():
              failure = _failed;
          }
        case SignInCancelled():
          break;
        case SignInFailed():
          failure = _failed;
      }
    } on Object {
      failure = _failed;
    }
    if (!mounted) {
      return;
    }
    if (signedIn != null) {
      widget.onSignedIn(signedIn);
    } else {
      setState(() => _failure = failure);
    }
  }

  @override
  Widget build(BuildContext context) => SignInStep(
    server: widget.server,
    title: widget.title,
    notice: _failure ?? widget.notice,
    onSignIn: widget.busy ? null : _signIn,
    declineLabel: widget.declineLabel,
    onDecline: widget.onDecline,
    busy: widget.busy,
    onUseAnotherAddress: widget.onUseAnotherAddress,
  );
}
