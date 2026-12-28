import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import 'sign_in_step.dart';

/// One browser sign-in, from the tap on Sign in to the account being kept or the attempt ending.
class SignInAttempt {
  SignInAttempt._(this._flow, this._turn);

  final SignInFlow _flow;
  final int _turn;
  bool _left = false;
  bool _commitAccepted = false;

  /// Set when adoption starts so another attempt cannot overlap its commit.
  bool _kept = false;

  /// Whether the person has not chosen anything else since the attempt started and the panel it
  /// started from is still on screen, or the attempt is already being kept. An abandoned attempt
  /// keeps nothing, writes nothing and shows nothing.
  bool get isCurrent =>
      !_left && (!_flow._closed || _kept) && _turn == _flow.generation();

  /// Whether the account record and credentials were committed, so the attempt can no longer be
  /// abandoned.
  bool get commitAccepted => _commitAccepted;
}

/// The one browser sign-in a page allows at a time. The page owns it; a panel only asks to
/// start one and shows whether one is running.
///
/// A sign-in has two phases. Until it reaches its commit point (the call to
/// [AccountSessions.adopt]) the person may do anything else on the page; doing so abandons it, and
/// the next Sign in may start a new attempt while the old browser is still open. From the commit
/// point until the account is kept or rolled back, the page holds every competing action ([hold]
/// tells it). Closing the panel invalidates the attempt even while adoption is waiting.
class SignInFlow extends ChangeNotifier {
  /// Creates the sign-in state of one page.
  SignInFlow({required this.generation, required this.hold, required this.log});

  /// Counts the person's explicit actions; an attempt that started at one value is abandoned when
  /// this reads another.
  final int Function() generation;

  /// Called with true right before the sign-in is kept and with false right after, however it
  /// ended; the page holds its competing actions in between.
  final void Function(bool keeping) hold;

  /// Takes the code of something worth logging; never anything the person or server said.
  final void Function(String code) log;

  SignInAttempt? _attempt;
  bool _closed = false;

  /// Whether a sign-in that was not abandoned is running; Sign in waits until it ends.
  bool get running {
    final attempt = _attempt;
    return attempt != null && (attempt.isCurrent || attempt._kept);
  }

  /// Starts an attempt, or null when one is running. An abandoned attempt does not count.
  SignInAttempt? begin() {
    if (_closed || running || _attempt?._kept == true) {
      return null;
    }
    final attempt = SignInAttempt._(this, generation());
    _attempt = attempt;
    notifyListeners();
    return attempt;
  }

  /// The panel the attempt started from is gone: the attempt is abandoned. Nothing is notified: a
  /// panel is gone while the tree is being rebuilt, and whatever shows next reads [running] when
  /// it builds. A kept attempt stays running until its guarded adoption settles.
  void leave(SignInAttempt attempt) {
    // A regular sign-in that has already been kept outlives its panel while
    // adoption settles. Reauthentication still has its owning route guard in
    // [isAttemptCurrent], so dismissing that route before commit abandons it.
    if (!attempt._kept) attempt._left = true;
  }

  /// Records that [attempt] crossed its irrevocable commit boundary.
  void acceptCommit(SignInAttempt attempt) => attempt._commitAccepted = true;

  /// Marks [attempt] as the one being kept and holds the page.
  void keep(SignInAttempt attempt) {
    attempt._kept = true;
    hold(true);
  }

  /// [attempt] is over, whatever its end. The page is released if it was holding.
  void end(SignInAttempt attempt) {
    if (attempt._kept) {
      hold(false);
    }
    if (identical(_attempt, attempt)) {
      _attempt = null;
      _changed();
    }
  }

  void _changed() {
    if (!_closed) {
      notifyListeners();
    }
  }

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }
}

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
    required this.app,
    required this.sessions,
    required this.browser,
    required this.httpClient,
    required this.flow,
    required this.onSignedIn,
    this.onCommitAccepted,
    this.canAdopt,
    this.mismatch,
    this.isAttemptCurrent,
    this.onUseAnotherAddress,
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

  /// What the app asks the server for: its own claimed callback and the scopes of the modules it
  /// shows.
  final OAuthApp app;

  /// Why the person is here; replaced by the outcome of an attempt.
  final String? notice;

  /// Keeps the sign-in once the browser is done.
  final AccountSessions sessions;

  /// Opens the server's sign-in page.
  final BrowserAuthenticator browser;

  /// The client the token request goes through.
  final http.Client httpClient;

  /// The sign-in that may run, shared by every panel of the page.
  final SignInFlow flow;

  /// Whether something else on the page is in flight, so no sign-in starts.
  final bool busy;

  /// Called with the session once it is stored.
  final void Function(AccountSession session) onSignedIn;

  /// Runs when credential and account-record writes have crossed their
  /// irrevocable commit boundary.
  final VoidCallback? onCommitAccepted;

  /// Validates a completed identity before account state is adopted.
  final bool Function(Server server, SignInSucceeded result)? canAdopt;

  /// What the person reads when [canAdopt] refuses; a general sentence when null.
  final String? mismatch;

  /// Keeps asynchronous adoption tied to its owning route and selection.
  final bool Function()? isAttemptCurrent;

  /// The text of a button that turns the step down; none when null.
  final String? declineLabel;

  /// What that button does.
  final VoidCallback? onDecline;

  /// Leaves for the address screen.
  final VoidCallback? onUseAnotherAddress;

  @override
  State<SignInPanel> createState() => _SignInPanelState();
}

class _SignInPanelState extends State<SignInPanel> {
  /// Anything that went wrong in a way no message covers, such as an exception.
  static const _unknown = "Sign-in didn't finish. Try again.";

  /// What the last attempt said; the page's own notice shows until an attempt ends without an
  /// account.
  String? _outcome;
  SignInAttempt? _attempt;
  final _signInFocus = FocusNode();

  @override
  void dispose() {
    final attempt = _attempt;
    if (attempt != null) {
      widget.flow.leave(attempt);
    }
    _signInFocus.dispose();
    super.dispose();
  }

  /// Everything the attempt needs is taken here, before the first await: what the widget says
  /// later belongs to whatever the page shows by then.
  Future<void> _signIn() async {
    final flow = widget.flow;
    final attempt = widget.busy ? null : flow.begin();
    if (attempt == null) {
      return;
    }
    _attempt = attempt;
    final server = widget.server;
    final sessions = widget.sessions;
    final onSignedIn = widget.onSignedIn;
    final canAdopt = widget.canAdopt;
    final mismatch = widget.mismatch;
    final isAttemptCurrent = widget.isAttemptCurrent;
    final onCommitAccepted = widget.onCommitAccepted;
    bool current() =>
        (mounted || attempt._kept) &&
        attempt.isCurrent &&
        (isAttemptCurrent?.call() ?? true);
    setState(() => _outcome = null);
    final client = OAuthClient(
      server: server,
      app: widget.app,
      browser: widget.browser,
      httpClient: widget.httpClient,
    );
    String? said;
    AccountSession? signedIn;
    try {
      SignInResult? result;
      try {
        result = await client.signIn(isCurrent: current);
      } on Object {
        result = null;
      }
      if (!current()) {
        // The person chose something else while the browser was open: nothing is kept, written or
        // shown. This check and the call to adopt share one turn of the event loop.
        flow.log('sign_in_abandoned');
        return;
      }
      switch (result) {
        case final SignInSucceeded done:
          if (canAdopt != null && !canAdopt(server, done)) {
            said =
                mismatch ??
                "That sign-in didn't match this account. Nothing was kept.";
            break;
          }
          flow.keep(attempt);
          switch (await sessions.adopt(
            server,
            done,
            isCurrent: current,
            onCommitAccepted: () {
              flow.acceptCommit(attempt);
              onCommitAccepted?.call();
            },
          )) {
            case SessionAdopted(:final session):
              signedIn = session;
            case AdoptFailed(:final failure):
              said = _adoptCopy(failure);
          }
        case SignInCancelled():
          said = "Sign-in didn't complete. Try again if you still want to sign in.";
        case SignInFailed(:final problem, :final message):
          said = switch (problem) {
            SignInProblem.browserLaunchFailed ||
            SignInProblem.authenticationSessionFailed ||
            SignInProblem.authenticationSessionCancelled => message,
            _ => _problemCopy(problem),
          };
        case null:
          said = _unknown;
      }
    } on Object {
      said = _unknown;
    } finally {
      flow.end(attempt);
    }
    if (!current() && !(signedIn != null && attempt.commitAccepted)) {
      return;
    }
    if (signedIn != null) {
      onSignedIn(signedIn);
      return;
    }
    // A kept sign-in outlives its panel, but a refusal has nothing left to show.
    if (!mounted) return;
    setState(() => _outcome = said);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _signInFocus.requestFocus();
      }
    });
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.flow,
    builder: (context, _) => SignInStep(
      server: widget.server,
      title: widget.title,
      notice: _outcome ?? widget.notice,
      signInFocus: _signInFocus,
      onSignIn: widget.busy || widget.flow.running ? null : _signIn,
      declineLabel: widget.declineLabel,
      onDecline: widget.onDecline,
      busy: widget.busy,
      onUseAnotherAddress: widget.onUseAnotherAddress,
    ),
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
  SignInProblem.browserLaunchFailed ||
  SignInProblem.authenticationSessionFailed ||
  SignInProblem.authenticationSessionCancelled =>
    "Sign-in couldn't start. Return to Stube and try again.",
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
  AdoptFailure.abandoned => 'That sign-in ended before it could be kept.',
};
