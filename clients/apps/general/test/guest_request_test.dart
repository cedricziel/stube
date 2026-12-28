import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/guest_request.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

const _origin = 'https://home.test:8443';
const _secret = 'abcdefghijklmnopqrstuvwxyz0123456789_abcdef';
const _link = '$_origin/s/#$_secret';
const _folder = '0190aa00-0000-7000-8000-000000000002';
const _path = '/api/files/v1/submissions/$_folder';

http.Response _grant(String? path) => http.Response(
  jsonEncode({'submission_url': path, 'access_token': 'guest'}),
  200,
);

void main() {
  for (final upload in [false, true]) {
    testWidgets(
      'abort delayed headers during ${upload ? "upload" : "redemption"}',
      (tester) async {
        final headers = Completer<http.StreamedResponse>();
        var aborted = false;
        var cancelled = false;
        final body = StreamController<List<int>>(
          onCancel: () => cancelled = true,
        );
        final client = MockClient.streaming((request, _) async {
          if (upload && request.url.path != _path) {
            return http.StreamedResponse(
              Stream.value(_grant(_path).bodyBytes),
              200,
            );
          }
          if (request case http.Abortable(:final abortTrigger?)) {
            unawaited(
              abortTrigger.then((_) {
                aborted = true;
              }),
            );
          }
          return headers.future;
        });
        Object? failure;
        Future<void> run() async {
          try {
            final grant = await GuestRequest.parse(_link)!.open(client);
            if (upload) await grant.prepare('form.pdf', [1])();
          } on GuestFailure catch (error) {
            failure = error;
          }
        }

        unawaited(run());
        await tester.pump();
        await tester.pump(const Duration(seconds: 30));
        expect(failure, upload ? GuestFailure.uncertain : GuestFailure.closed);
        expect(aborted, isTrue);
        headers.complete(http.StreamedResponse(body.stream, 200));
        await tester.pump();
        expect(cancelled, isTrue);
        unawaited(body.close());
      },
    );
  }

  for (final scenario in ['rejected', 'idle', 'oversized', 'trickling']) {
    testWidgets('release redemption response ($scenario)', (tester) async {
      var cancelled = false;
      final body = StreamController<List<int>>(
        onCancel: () => cancelled = true,
      );
      final client = MockClient.streaming(
        (_, _) async => http.StreamedResponse(
          body.stream,
          scenario == 'rejected' ? 403 : 200,
        ),
      );
      Object? failure;
      unawaited(
        GuestRequest.parse(_link)!
            .open(client)
            .then<void>(
              (_) => fail('Unexpected grant'),
              onError: (Object error) {
                failure = error;
              },
            ),
      );
      await tester.pump();
      if (scenario == 'idle') {
        await tester.pump(const Duration(seconds: 15));
      } else if (scenario == 'oversized') {
        body.add(List.filled(16385, 32));
        await tester.pump();
      } else if (scenario == 'trickling') {
        expect(body.hasListener, isTrue);
        for (var i = 0; i < 3; i++) {
          body.add([32]);
          await tester.pump(const Duration(seconds: 10));
        }
      }
      expect(cancelled, isTrue);
      expect(failure, GuestFailure.closed);
      unawaited(body.close());
    });
  }

  test('only canonical HTTPS fragment links are reviewable', () {
    for (final origin in [
      'http://home.test',
      'https://user@host',
      'https://host?x',
      'https://host/..',
      'https://host\\bad',
      'https://host:99999',
    ]) {
      expect(GuestRequest.parse('$origin/s/#$_secret'), isNull);
    }
    for (final link in [
      '$_link?',
      '$_origin/s/?token=$_secret',
      '$_origin/s/#short',
    ]) {
      expect(GuestRequest.parse(link), isNull);
    }
  });

  test('redeem privately and retry the identical guest upload', () async {
    final calls = <http.Request>[];
    final client = MockClient((r) async {
      calls.add(r);
      expect(r.followRedirects, isFalse);
      expect(r.url.origin, _origin);
      expect(r.headers['cookie'], isNull);
      if (calls.length == 1) {
        expect(r.headers['authorization'], isNull);
        expect(r.url.path, '/api/v1/share-links/redeem');
        expect(jsonDecode(r.body), {'token': _secret});
        return _grant(_path);
      }
      expect(r.method, 'POST');
      expect(r.url.path, _path);
      expect(r.url.queryParameters, {'name': 'a & b.pdf'});
      expect(r.headers['authorization'], 'Bearer guest');
      expect(r.bodyBytes, [3, 4]);
      if (calls.length == 2) throw http.ClientException('private');
      return http.Response('', 204);
    });
    final request = GuestRequest.parse(_link)!;
    expect(request.origin, _origin);
    final grant = await request.open(client);
    expect(grant.folder, _folder);
    final send = grant.prepare('a & b.pdf', [3, 4]);
    await expectLater(send(), throwsA(GuestFailure.uncertain));
    await send();
    final key = calls[1].headers['idempotency-key'];
    expect(key, matches(r'^".+"$'));
    expect(calls.last.headers['idempotency-key'], key);
  });

  test('reject viewer links, redirects and unexpected destinations', () async {
    for (final path in [
      null,
      'https://other.test$_path',
      '//other.test$_path',
      '$_path?x',
      '$_path/..',
      '/api/photos/v1/submissions/$_folder',
    ]) {
      await expectLater(
        GuestRequest.parse(_link)!.open(MockClient((_) async => _grant(path))),
        throwsA(GuestFailure.closed),
      );
    }
  });

  testWidgets('a slow upload goes on while bytes move, and reports them', (
    tester,
  ) async {
    var received = 0;
    int? declared;
    final client = MockClient.streaming((request, body) async {
      if (request.url.path != _path) {
        return http.StreamedResponse(
          Stream.value(_grant(_path).bodyBytes),
          200,
        );
      }
      declared = request.contentLength;
      await for (final chunk in body) {
        received += chunk.length;
        await Future<void>.delayed(const Duration(seconds: 20));
      }
      // Its cancellation must complete inside the test's fake time.
      final answer = StreamController<List<int>>(onCancel: () async {});
      addTearDown(() => unawaited(answer.close()));
      return http.StreamedResponse(answer.stream, 204);
    });
    final sent = <double>[];
    var done = false;
    unawaited(() async {
      final grant = await GuestRequest.parse(_link)!.open(client);
      await grant.prepare(
        'film.mp4',
        Uint8List(200000),
        onProgress: sent.add,
      )();
      done = true;
    }());
    for (var i = 0; i < 12 && !done; i++) {
      await tester.pump(const Duration(seconds: 10));
    }
    expect(done, isTrue);
    expect((declared, received), (200000, 200000));
    expect(sent.length, greaterThan(1));
    expect(sent.last, 1);
  });

  test(
    'a prepared upload takes the file buffer over instead of copying it',
    () async {
      late List<int> sent;
      final grant = await GuestRequest.parse(_link)!.open(
        MockClient((r) async {
          if (r.url.path != _path) return _grant(_path);
          sent = r.bodyBytes;
          return http.Response('', 204);
        }),
      );
      final bytes = Uint8List.fromList([1, 2]);
      final send = grant.prepare('a', bytes);
      // Only a second copy would still hold the old byte.
      bytes[0] = 9;
      await send();
      expect(sent, [9, 2]);
    },
  );

  testWidgets('an upload that stops moving is given up', (tester) async {
    var aborted = false;
    final client = MockClient.streaming((request, body) async {
      if (request.url.path != _path) {
        return http.StreamedResponse(
          Stream.value(_grant(_path).bodyBytes),
          200,
        );
      }
      if (request case http.Abortable(:final abortTrigger?)) {
        unawaited(abortTrigger.then((_) => aborted = true));
      }
      body.listen((_) {}).pause();
      return Completer<http.StreamedResponse>().future;
    });
    Object? failure;
    unawaited(() async {
      try {
        final grant = await GuestRequest.parse(_link)!.open(client);
        await grant.prepare('film.mp4', Uint8List(200000))();
      } on GuestFailure catch (error) {
        failure = error;
      }
    }());
    await tester.pump();
    await tester.pump(const Duration(seconds: 30));
    expect(failure, GuestFailure.uncertain);
    expect(aborted, isTrue);
  });

  for (final status in [301, 307, 401, 403, 404]) {
    test('refuse $status at redemption and submission', () async {
      final request = GuestRequest.parse(_link)!;
      final client = MockClient((_) async => http.Response('', status));
      await expectLater(request.open(client), throwsA(GuestFailure.closed));
      final grant = await request.open(
        MockClient(
          (r) async =>
              r.url.path == _path ? http.Response('', status) : _grant(_path),
        ),
      );
      await expectLater(
        grant.prepare('x', [1])(),
        throwsA(GuestFailure.closed),
      );
    });
  }
}
