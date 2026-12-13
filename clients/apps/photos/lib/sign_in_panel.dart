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
/// Nothing is stored unless the whole sign-in checks out. Sign in waits for the whole attempt,
/// and one tap is one attempt even when two taps land in the same frame. An attempt that ends
/// without an account (the browser closed, the server refused, the sign-in could not be kept)
/// says so in one plain line, changes nothing that was saved, keeps the step's other buttons, and
/// puts focus back on Sign in to try again.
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
  /// Anything that went wrong in a way no message covers, such as an exception.
  static const _unknown = "Sign-in didn't finish. Try again.";

  /// What the last attempt said; the page's own notice shows until an attempt ends without an
  /// account.
  String? _outcome;
  bool _working = false;
  final _signInFocus = FocusNode();

  @override
  void dispose() {
    _signInFocus.dispose();
    super.dispose();
  }

  Future<void> _signIn() async {
    if (_working || widget.busy) {
      return;
    }
    setState(() {
      _working = true;
      _outcome = null;
    });
    final client = OAuthClient(
      server: widget.server,
      app: photosOAuthApp,
      browser: widget.browser,
      httpClient: widget.httpClient,
    );
    String? said;
    AccountSession? signedIn;
    try {
      switch (await client.signIn()) {
        case final SignInSucceeded done:
          switch (await widget.sessions.adopt(widget.server, done)) {
            case SessionAdopted(:final session):
              signedIn = session;
            case AdoptFailed(:final failure):
              said = _adoptCopy(failure);
          }
        case SignInCancelled():
          said = 'Sign-in was cancelled.';
        case SignInFailed(:final problem):
          said = _problemCopy(problem);
      }
    } on Object {
      said = _unknown;
    }
    if (!mounted) {
      return;
    }
    if (signedIn != null) {
      widget.onSignedIn(signedIn);
      return;
    }
    setState(() {
      _working = false;
      _outcome = said;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _signInFocus.requestFocus();
      }
    });
  }

  @override
  Widget build(BuildContext context) => SignInStep(
    server: widget.server,
    title: widget.title,
    notice: _outcome ?? widget.notice,
    signInFocus: _signInFocus,
    onSignIn: widget.busy || _working ? null : _signIn,
    declineLabel: widget.declineLabel,
    onDecline: widget.onDecline,
    busy: widget.busy,
    onUseAnotherAddress: widget.onUseAnotherAddress,
  );
}

/// What the person reads when the server's sign-in ended without an account. Never the server's
/// own words, which can name hosts and paths.
String _problemCopy(SignInProblem problem) => switch (problem) {
  SignInProblem.stateMismatch =>
    "That sign-in didn't match this one, so nothing was kept. Try again.",
  SignInProblem.issuerMismatch => 'That sign-in came from somewhere else, so nothing was kept. Try again, or use a different address.',
  SignInProblem.accessDenied =>
    "The server didn't let you in. Try again, or ask whoever runs it.",
  SignInProblem.authorizationFailed =>
    "The server couldn't start the sign-in. Try again.",
  SignInProblem.tokenRequestFailed =>
    "The server didn't finish the sign-in. Try again.",
  SignInProblem.invalidIdToken => "The server's answer couldn't be trusted, so nothing was kept. Try again, or use a different address.",
};

/// What the person reads when a sign-in could not be kept on this phone. Nothing was kept.
String _adoptCopy(AdoptFailure failure) => switch (failure) {
  AdoptFailure.serverNotReady => "This server's sign-in setup isn't ready. Try again, or use a different address.",
  AdoptFailure.issuerMismatch => "This server's sign-in doesn't match its address, so nothing was kept. Use a different address.",
  AdoptFailure.noRefreshToken =>
    "The server wouldn't keep you signed in, so nothing was kept. Try again.",
  AdoptFailure.invalidAccount =>
    "The server didn't say who signed in, so nothing was kept. Try again.",
  AdoptFailure.accountLocked =>
    'Another task is signing in to this account. Try again in a moment.',
  AdoptFailure.storageUnavailable =>
    "Couldn't use this phone's storage to keep your sign-in. Try again.",
  AdoptFailure.accountNotSaved =>
    "Couldn't save your sign-in on this phone. Try again.",
  AdoptFailure.inconsistent =>
    "Your sign-in couldn't be kept cleanly. Try again to finish it.",
};
