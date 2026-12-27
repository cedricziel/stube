import 'package:http/http.dart' as http;

import 'account_sessions.dart';
import 'canonical_origin.dart';
import 'oauth_client.dart';
import 'revoke.dart';
import 'secret_store.dart';
import 'server.dart';

/// Why a [StepUp] did not run its action.
enum StepUpProblem {
  /// The person closed the browser.
  cancelled,

  /// The server refused the sign-in, for example for someone outside the household.
  denied,

  /// Someone else signed in; their sign-in was discarded.
  otherAccount,

  /// The sign-in is for another household; it was discarded.
  otherHousehold,

  /// The session or the page that asked changed meanwhile.
  abandoned,

  /// The sign-in could not be started or completed.
  failed,
}

/// A step-up that ended before its action; the current session is as it was.
final class StepUpStopped implements Exception {
  /// Creates the outcome.
  const StepUpStopped(this.problem);

  /// Why the action did not run.
  final StepUpProblem problem;

  @override
  String toString() => 'StepUpStopped(${problem.name})';
}

/// Asks for a fresh sign-in of the current account for one sensitive action.
///
/// The fresh sign-in never becomes the app's session. Replacing the session would revoke the old
/// grant together with the module pages handed over from it, and end uploads running there. Its
/// access token stays in memory for the action and its grant is revoked afterwards.
final class StepUp {
  /// Creates the step-up of [session]; use [AccountSessions.stepUp].
  StepUp({
    required this.session,
    required this.app,
    required this.browser,
    required this._secrets,
    required http.Client httpClient,
  }) : _http = httpClient;

  /// The session whose account and household the fresh sign-in must match.
  final AccountSession session;

  /// The app that signs in.
  final OAuthApp app;

  /// The platform browser.
  final BrowserAuthenticator browser;

  final SecretStore _secrets;
  final http.Client _http;

  /// Runs [action] once with a fresh access token for [household], then ends that sign-in.
  ///
  /// [isCurrent] says whether the caller still wants the action. Throws [StepUpStopped] when
  /// [action] did not run, and whatever [action] throws.
  Future<T> run<T>({
    required String household,
    required bool Function() isCurrent,
    required Future<T> Function(String accessToken) action,
  }) async {
    // One leftover at most, and none that this server could never end.
    if (trustedRevocationEndpoint(session.server) == null ||
        !await endLeftover()) {
      throw const StepUpStopped(StepUpProblem.failed);
    }
    String? issued;
    var stored = false;
    try {
      final result =
          await OAuthClient(
            server: session.server,
            app: app,
            browser: browser,
            httpClient: _http,
          ).signIn(
            isCurrent: isCurrent,
            freshFor: household,
            onIssued: (refreshToken) async {
              issued = refreshToken;
              try {
                await _secrets.write(_stepUpKey(session.server), refreshToken);
                stored = true;
              } on Object {
                // Refused below; the token in memory is still revoked.
              }
            },
          );
      final problem = switch (result) {
        _ when !isCurrent() => StepUpProblem.abandoned,
        SignInCancelled() ||
        SignInFailed(
          problem: SignInProblem.authenticationSessionCancelled,
        ) => StepUpProblem.cancelled,
        SignInFailed(problem: SignInProblem.accessDenied) =>
          StepUpProblem.denied,
        SignInFailed() => StepUpProblem.failed,
        SignInSucceeded(:final account)
            when account.subject != session.record.accountId =>
          StepUpProblem.otherAccount,
        SignInSucceeded(:final account) when account.household != household =>
          StepUpProblem.otherHousehold,
        SignInSucceeded() when !stored => StepUpProblem.failed,
        SignInSucceeded() => null,
      };
      if (problem != null) throw StepUpStopped(problem);
      return await action((result as SignInSucceeded).tokens.accessToken);
    } finally {
      if (issued case final token?) await _end(token);
    }
  }

  /// Ends a fresh sign-in that an earlier run could not; false when one may still be left.
  Future<bool> endLeftover() =>
      endStepUpLeftover(_secrets, _http, session.server);

  Future<bool> _end(String token) =>
      _endFreshSignIn(_secrets, _http, session.server, token);
}

/// The fresh refresh token until the server confirms its end. Nothing restores a session from it.
String _stepUpKey(Server server) =>
    'stube.step-up.${canonicalOrigin(server.origin)}';

/// Ends the fresh sign-in that a [StepUp] on [server] left behind; false when one may still be
/// left, and then its entry stays for the next try. Without one no request is made.
Future<bool> endStepUpLeftover(
  SecretStore secrets,
  http.Client client,
  Server server,
) async {
  try {
    final left = await secrets.read(_stepUpKey(server));
    return left == null || await _endFreshSignIn(secrets, client, server, left);
  } on Object {
    return false;
  }
}

Future<bool> _endFreshSignIn(
  SecretStore secrets,
  http.Client client,
  Server server,
  String token,
) async {
  final endpoint = trustedRevocationEndpoint(server);
  if (endpoint == null || !await revokeRefreshToken(client, endpoint, token)) {
    return false;
  }
  final key = _stepUpKey(server);
  try {
    // A newer fresh sign-in may have taken the entry meanwhile.
    if (await secrets.read(key) == token) await secrets.delete(key);
    return true;
  } on Object {
    // Revoked, so harmless; the next call clears it.
    return false;
  }
}
