import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

/// The stop reason of a run whose freshly refreshed sign-in the server refused too.
const signInRefused = 'sign-in-refused';

const _unauthenticated = 'urn:stube:problem:unauthenticated';

/// Watches one backup run's requests for a server that keeps refusing the sign-in.
///
/// The first refused request is left to the client, which refreshes the token. A refusal of
/// any other token after that is answered with a problem the client neither refreshes nor
/// signs out for, and nothing more reaches the server. An accepted request of the refused
/// kind forgets the refusal, so a token that expires later in a long run is refreshed again.
/// A refresh the server refuses is not seen here and ends the session as it does elsewhere.
final class BackupSignIn {
  ({String token, String method})? _first;
  final _refused = Completer<void>();

  /// Whether the server refused a refreshed sign-in too.
  bool get refused => _refused.isCompleted;

  /// Completes when [refused] becomes true.
  Future<void> get whenRefused => _refused.future;

  /// [inner] as the run's requests go through it.
  http.Client watching(http.Client inner) => _Watching(inner, this);
}

final class _Watching extends http.BaseClient {
  _Watching(this.inner, this.signIn);

  final http.Client inner;
  final BackupSignIn signIn;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final token = request.headers['authorization'];
    if (token == null) return inner.send(request);
    if (signIn.refused) return _stopped(request);
    final response = await inner.send(request);
    final first = signIn._first;
    if (response.statusCode != 401) {
      if (first?.method == request.method && first?.token != token) {
        signIn._first = null;
      }
      return response;
    }
    final answer = await http.Response.fromStream(response);
    if (StubeProblem.fromResponse(answer).type == _unauthenticated) {
      if (first == null) {
        signIn._first = (token: token, method: request.method);
      } else if (first.token != token) {
        if (!signIn.refused) signIn._refused.complete();
        return _stopped(request);
      }
    }
    return http.StreamedResponse(
      Stream.value(answer.bodyBytes),
      answer.statusCode,
      headers: answer.headers,
      request: request,
    );
  }

  static http.StreamedResponse _stopped(http.BaseRequest request) =>
      http.StreamedResponse(
        Stream.value(
          utf8.encode(
            jsonEncode({
              'type': 'urn:stube:problem:sign-in-refused',
              'title': 'The server did not accept the sign-in',
              'status': 401,
            }),
          ),
        ),
        401,
        headers: const {'content-type': 'application/problem+json'},
        request: request,
      );
}
