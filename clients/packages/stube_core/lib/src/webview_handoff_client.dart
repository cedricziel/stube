import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;

import 'account_sessions.dart';

/// The request header that carries a handoff code to `GET /bff/handoff`.
///
/// The name is part of the server contract (client-architecture D28): a code is
/// never put in the URL.
const handoffCodeHeader = 'Stube-Handoff-Code';

final _codeShape = RegExp(r'^[A-Za-z0-9_-]{1,128}$');

/// A single-use code that signs a webview in, valid for at most 60 seconds.
///
/// Holds a credential, so it prints as redacted and the value leaves only
/// through [reveal], which the one request that redeems it calls.
final class HandoffCode {
  /// Wraps a code the server issued.
  const HandoffCode(this._value);

  final String _value;

  /// The value for the [handoffCodeHeader] header of exactly one request.
  String reveal() => _value;

  @override
  String toString() => 'HandoffCode(redacted)';
}

/// Why no code was issued.
enum HandoffIssueFailure {
  /// The server no longer accepts the app's token: the person signs in again.
  signInAgain,

  /// The server refuses this client or account a webview session (403).
  forbidden,

  /// Too many codes were requested (429); a later attempt may succeed.
  rateLimited,

  /// The server, the network or the reply was unusable; a later attempt may
  /// succeed.
  unavailable,

  /// The account session or household changed while the request ran; the reply
  /// belongs to nobody and was dropped.
  superseded,
}

/// A failed [WebviewHandoffClient.issue].
///
/// The message never holds a code or a token.
final class HandoffIssueException implements Exception {
  /// Creates the failure.
  const HandoffIssueException(this.failure);

  /// What went wrong.
  final HandoffIssueFailure failure;

  /// A fixed description of [failure].
  String get message => 'No handoff code issued: ${failure.name}';

  @override
  String toString() => 'HandoffIssueException($message)';
}

/// Issues the codes a webview redeems for its own session.
abstract interface class HandoffCodeSource {
  /// Asks for one fresh code; every attempt needs its own.
  ///
  /// Throws [HandoffIssueException].
  Future<HandoffCode> issue();
}

/// `POST /bff/handoff` for one exact account session (client-architecture D28).
///
/// The request carries the app's access token as a bearer and no cookie. The
/// app's refresh token never leaves [session]. Nothing here logs a code or a
/// token.
final class WebviewHandoffClient implements HandoffCodeSource {
  /// Creates a client bound to [session].
  const WebviewHandoffClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.timeout = const Duration(seconds: 10),
  });

  /// The account and server the webview signs in to.
  final AccountSession session;

  /// Shared HTTP transport; it must not carry cookies.
  final http.Client httpClient;

  /// Whether this exact session is still the active one.
  final bool Function() isCurrent;

  /// Called once when the server confirmed it no longer accepts the account.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// How long one request may take.
  final Duration timeout;

  @override
  Future<HandoffCode> issue() async {
    final household = session.tokens.household;
    void checkSession() {
      if (!isCurrent() || session.tokens.household != household) {
        throw const HandoffIssueException(HandoffIssueFailure.superseded);
      }
    }

    Future<http.Response> request({required bool refresh}) async {
      checkSession();
      final token = await _token(refresh: refresh);
      checkSession();
      final response = await _post(token);
      checkSession();
      return response;
    }

    final first = await request(refresh: false);
    final response = first.statusCode == 401
        ? await request(refresh: true)
        : first;
    return _code(response);
  }

  Future<String> _token({required bool refresh}) async {
    String? token;
    try {
      token = refresh
          ? await session.tokens.refresh()
          : await session.tokens.accessTokenFor();
    } on Object {
      token = null;
    }
    if (token != null) return token;
    if (session.tokens.serverConfirmedRevocation) {
      await _signInAgain();
    }
    throw const HandoffIssueException(HandoffIssueFailure.unavailable);
  }

  Future<http.Response> _post(String token) async {
    try {
      return await httpClient
          .post(
            session.server.origin.resolve('/bff/handoff'),
            headers: {
              'authorization': 'Bearer $token',
              'accept': 'application/json',
            },
          )
          .timeout(timeout);
    } on Exception {
      throw const HandoffIssueException(HandoffIssueFailure.unavailable);
    }
  }

  Future<Never> _signInAgain() async {
    if (isCurrent()) await onAuthenticationFailure(session);
    throw const HandoffIssueException(HandoffIssueFailure.signInAgain);
  }

  Future<HandoffCode> _code(http.Response response) async {
    switch (response.statusCode) {
      case 201:
        final code = _codeOf(response.body);
        if (code == null) {
          throw const HandoffIssueException(HandoffIssueFailure.unavailable);
        }
        return HandoffCode(code);
      case 401:
        return _signInAgain();
      case 403:
        throw const HandoffIssueException(HandoffIssueFailure.forbidden);
      case 429:
        throw const HandoffIssueException(HandoffIssueFailure.rateLimited);
      default:
        throw const HandoffIssueException(HandoffIssueFailure.unavailable);
    }
  }

  String? _codeOf(String body) {
    try {
      final json = jsonDecode(body);
      final code = json is Map<String, dynamic> ? json['code'] : null;
      return code is String && _codeShape.hasMatch(code) ? code : null;
    } on FormatException {
      return null;
    }
  }
}
