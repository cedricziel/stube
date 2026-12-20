// The landing guard also serves Files: a request that carries no deadline is sent exactly as
// before, and one that carries one is asked once, after the guard's own awaits and right
// before the send.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/landing_files_adapter.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/stube_core.dart' show RequestDeadline;
import 'package:stube_core/stube_core.dart' show RequestPastDeadline;

// A request whose body is read at a moment the test controls.
final class _Request extends http.BaseRequest {
  _Request(this.onRead) : super('POST', Uri.parse('https://home.example/x'));

  final void Function() onRead;

  @override
  http.ByteStream finalize() {
    super.finalize();
    onRead();
    return http.ByteStream.fromBytes(const [1, 2, 3]);
  }
}

void main() {
  late List<http.BaseRequest> sent;
  late http.Client inner;

  setUp(() {
    sent = [];
    inner = MockClient.streaming((request, body) async {
      sent.add(request);
      return http.StreamedResponse(Stream.value(const [0]), 200);
    });
  });

  http.Client guarded({bool Function()? isCurrent, Future<void>? cancel}) =>
      LandingGuard(
        isCurrent: isCurrent ?? () => true,
        cancel: cancel,
      ).wrap(inner);

  Future<Object?> outcome(Future<Object?> call) async {
    try {
      return await call;
    } on Object catch (e) {
      return e;
    }
  }

  test('with no deadline the request is sent as before', () async {
    final response = await guarded().send(_Request(() {}));

    expect(response.statusCode, 200);
    expect(sent, hasLength(1));
  });

  test('a deadline that has not passed lets it go, asked once', () async {
    var asked = 0;
    final response = await RequestDeadline.run(() {
      asked++;
      return false;
    }, () => guarded().send(_Request(() {})));

    expect(response.statusCode, 200);
    expect(asked, 1);
    expect(sent, hasLength(1));
  });

  test('the deadline is asked after the body was read: crossing there sends nothing', () async {
    var bodyRead = false;
    final result = await outcome(
      RequestDeadline.run(
        () => bodyRead,
        () => guarded().send(_Request(() => bodyRead = true)),
      ),
    );

    expect(result, isA<RequestPastDeadline>());
    expect(sent, isEmpty);
  });

  test('a stale run or a cancel is reported before the deadline', () async {
    final stale = await outcome(
      RequestDeadline.run(
        () => true,
        () => guarded(isCurrent: () => false).send(_Request(() {})),
      ),
    );
    final done = Completer<void>()..complete();
    final cancelled = await outcome(
      RequestDeadline.run(
        () => true,
        () => guarded(cancel: done.future).send(_Request(() {})),
      ),
    );

    expect((stale as RemoteFailure).kind, RemoteFailureKind.stale);
    expect((cancelled as RemoteFailure).kind, RemoteFailureKind.cancelled);
    expect(sent, isEmpty);
  });

  test('a deadline that throws sends nothing and leaks nothing', () async {
    final result = await outcome(
      RequestDeadline.run(
        () => throw StateError('secret-marker'),
        () => guarded().send(_Request(() {})),
      ),
    );

    expect(result, isA<http.ClientException>());
    expect('$result', isNot(contains('secret-marker')));
    expect(sent, isEmpty);
  });

  test('two overlapping requests keep their own deadlines', () async {
    final client = guarded();
    final first = outcome(
      RequestDeadline.run(() => true, () => client.send(_Request(() {}))),
    );
    final second = outcome(
      RequestDeadline.run(() => false, () => client.send(_Request(() {}))),
    );

    final results = await Future.wait([first, second]);

    expect(results[0], isA<RequestPastDeadline>());
    expect(results[1], isA<http.StreamedResponse>());
    expect(sent, hasLength(1));
  });
}
