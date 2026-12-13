import 'dart:async';

import 'package:http/http.dart' as http;

/// Gives an in-memory client the one thing `IOClient` does: a request whose abort trigger
/// fires fails with a `RequestAbortedException`, whatever the server was doing.
class AbortAwareClient extends http.BaseClient {
  AbortAwareClient(this._inner);

  final http.Client _inner;

  @override
  void close() => _inner.close();

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final trigger = request is http.Abortable ? request.abortTrigger : null;
    final sent = _inner.send(request);
    if (trigger == null) return sent;
    final settled = Completer<http.StreamedResponse>();
    sent.then(
      (response) {
        if (!settled.isCompleted) settled.complete(response);
      },
      onError: (Object error, StackTrace stack) {
        if (!settled.isCompleted) settled.completeError(error, stack);
      },
    );
    trigger.then((_) {
      if (!settled.isCompleted) {
        settled.completeError(http.RequestAbortedException(request.url));
      }
    });
    return settled.future;
  }
}
