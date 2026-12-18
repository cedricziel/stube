import 'dart:async';
import 'dart:collection';
import 'dart:convert';

import 'package:http/http.dart' as http;

/// One scripted answer to a request of [FakeSseClient].
class FakeReply {
  FakeReply._(this.status, this.headers);

  /// A `200 text/event-stream` whose body the test writes to.
  factory FakeReply.stream() =>
      FakeReply._(200, {'content-type': 'text/event-stream'});

  /// An answer with only a status line.
  factory FakeReply.status(
    int status, {
    Map<String, String> headers = const {},
  }) => FakeReply._(status, headers);

  final int status;
  final Map<String, String> headers;
  final _body = StreamController<List<int>>();
  var _cancelled = false;

  /// Whether the client stopped listening or aborted.
  bool get cancelled => _cancelled;

  /// Writes [text] to the body.
  void send(String text) => _body.add(utf8.encode(text));

  /// Ends the body, as a server that closes the connection.
  Future<void> close() => _body.close();

  /// Fails the body, as a connection that breaks.
  void fail() => _body.addError(http.ClientException('connection lost'));
}

/// An HTTP client that answers from a script and records what it was asked.
class FakeSseClient extends http.BaseClient {
  final requests = <http.BaseRequest>[];
  final _script = Queue<FakeReply>();

  /// Queues the answer to the next request.
  FakeReply queue(FakeReply reply) {
    _script.add(reply);
    return reply;
  }

  /// The header [name] of request [index].
  String? header(int index, String name) => requests[index].headers[name];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    requests.add(request);
    if (_script.isEmpty) {
      throw StateError('no reply scripted for ${request.url}');
    }
    final reply = _script.removeFirst();
    reply._body.onCancel = () => reply._cancelled = true;
    if (request is http.Abortable) {
      unawaited(
        request.abortTrigger?.then((_) {
          reply._cancelled = true;
          if (reply._body.isClosed) return;
          if (reply._body.hasListener) {
            reply._body.addError(http.RequestAbortedException(request.url));
          }
          unawaited(reply._body.close());
        }),
      );
    }
    if (reply.status != 200) unawaited(reply._body.close());
    return http.StreamedResponse(
      reply._body.stream,
      reply.status,
      headers: reply.headers,
      isRedirect: reply.status >= 300 && reply.status < 400,
      request: request,
    );
  }
}
