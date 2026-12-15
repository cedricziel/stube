import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const home = 'https://home.example.org';
const link = '$home/.well-known/openid-configuration';
final now = DateTime.utc(2026);

/// An in-memory transport that records what the fetch sent and, like `IOClient`, fails a pending
/// send with a `RequestAbortedException` as soon as the request's abort trigger completes.
class Wire extends http.BaseClient {
  Wire(this.handler);

  final Future<http.StreamedResponse> Function(http.BaseRequest) handler;
  final sent = <http.BaseRequest>[];
  var aborts = 0;
  var closes = 0;

  @override
  void close() => closes++;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    sent.add(request);
    final trigger = (request as http.Abortable).abortTrigger;
    final settled = Completer<http.StreamedResponse>();
    handler(request).then(
      (r) => settled.isCompleted ? null : settled.complete(r),
      onError: (Object e, StackTrace s) =>
          settled.isCompleted ? null : settled.completeError(e, s),
    );
    trigger?.then((_) {
      aborts++;
      if (!settled.isCompleted) {
        settled.completeError(http.RequestAbortedException(request.url));
      }
    });
    return settled.future;
  }
}

class CountingStorage extends InMemoryServerStorage {
  var saves = 0;

  @override
  Future<void> save(List<Server> servers) {
    saves++;
    return super.save(servers);
  }
}

ServerRegistry registryOn(http.Client wire, {ServerStorage? storage}) =>
    ServerRegistry.release(
      httpClient: wire,
      storage: storage ?? InMemoryServerStorage(),
      clock: () => now,
    );

Map<String, Object?> doc({
  String? publicUrl = home,
  String? link = link,
  Map<String, Object?> extra = const {},
}) => {
  'name': 'Home',
  'version': '0.1.0',
  'public_url': ?publicUrl,
  'modules': <Object?>[],
  'links': <String, Object?>{'openid-configuration': ?link},
  ...extra,
};

Server server({
  String origin = home,
  Map<String, Object?>? body,
  bool fresh = false,
}) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo.fromJson(body ?? doc()),
  metadata: fresh
      ? OpenIdMetadata.validated({
          'issuer': origin,
          'authorization_endpoint': '$origin/oauth/authorize',
          'token_endpoint': '$origin/oauth/token',
          'jwks_uri': '$origin/.well-known/jwks.json',
        }, expectedIssuer: Uri.parse(origin))
      : null,
  metadataExpiresAt: fresh ? now.add(const Duration(hours: 1)) : null,
);

http.StreamedResponse reply(
  int status, [
  Object? body,
  Map<String, String> headers = const {},
]) => http.StreamedResponse(
  Stream.value(
    utf8.encode(body is String ? body : (body == null ? '' : jsonEncode(body))),
  ),
  status,
  headers: headers,
);

Matcher failed(DiscoveryFailureReason reason, {DateTime? retryAt}) =>
    isA<DiscoveryFetchFailed>()
        .having((f) => f.reason, 'reason', reason)
        .having((f) => f.retryAt, 'retryAt', retryAt);

Matcher superseded([DateTime? retryAt]) => isA<DiscoveryFetchSuperseded>()
    .having((s) => s.retryAt, 'retryAt', retryAt);

/// A response body the test controls; it is closed when the test ends. [listens] counts the
/// subscriptions ever made, so a test can prove a body was never read, not just not read now.
class Body {
  Body({bool sync = false, bool failCancel = false}) {
    _controller = StreamController(
      sync: sync,
      onListen: () => listens++,
      onCancel: failCancel
          ? () => Future<void>.error(StateError('cleanup'))
          : null,
    );
    addTearDown(close);
  }

  late final StreamController<List<int>> _controller;
  var listens = 0;

  Stream<List<int>> get stream => _controller.stream;
  bool get hasListener => _controller.hasListener;

  void add(List<int> chunk) => _controller.add(chunk);
  void addError(Object error) => _controller.addError(error);
  void close() => unawaited(_controller.close());
}

/// Records the abort but leaves every send pending, so a test can complete it late with an
/// error or a response and see what the fetch does with it.
class PendingWire extends http.BaseClient {
  final sends = <Completer<http.StreamedResponse>>[];
  var aborts = 0;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    final pending = Completer<http.StreamedResponse>();
    sends.add(pending);
    unawaited((request as http.Abortable).abortTrigger?.then((_) => aborts++));
    return pending.future;
  }
}

/// A client whose `send` throws before it returns a future.
class ThrowingWire extends http.BaseClient {
  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      throw http.ClientException('send failed at once');
}
