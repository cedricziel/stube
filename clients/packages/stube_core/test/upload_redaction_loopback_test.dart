import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart' show BytesSource;

const _token = 'tok-SENTINEL-9d41';
const _bodyText = 'BODY-SENTINEL-b2c8';
const _problemText = 'PROBLEM-SENTINEL-77f0';
const _idempotencyKey = 'key-SENTINEL-0a5e';
const _uploadId = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b';
const _uploadPath = '/api/v1/uploads/$_uploadId';

// Large enough for a reset to land in the middle of it.
final _body = utf8.encode(_bodyText * 4000);
final _hash = 'ab' * 32;

/// What a loopback server does with the request it was handed.
typedef _Handler = Future<void> Function(HttpRequest request, List<int> body);

/// Everything an [UploadResult] says, as one string, for the sentinels to hide from.
String _everything(UploadResult result) {
  final parts = <Object?>[result, result.stateCleanupFailed];
  if (result is UploadFailure) {
    parts.addAll([result.kind, result.kind.name, result.retryable]);
  }
  if (result is UploadFailed) parts.add(result.cause);
  if (result is UploadServerFailure) {
    parts.addAll([result.status, result.problemType]);
  }
  return parts.join(' | ');
}

/// The bytes of the body that a leak could show, in the shapes it could take.
final _prefix = _body.take(24).toList();

/// What [text] shows of what must stay hidden, with the server on [port].
///
/// The byte list is searched as Dart prints a list (`[1, 2, 3]`), as a bare comma list and
/// as base64, so a failure that formats the bytes into its text is caught.
Set<String> _leaked(String text, int port) {
  final hidden = <String>{
    _token,
    'SENTINEL',
    _idempotencyKey,
    _uploadId,
    '/api/v1',
    _bodyText,
    base64.encode(_prefix),
    '$_prefix',
    _prefix.join(', '),
    _prefix.join(','),
    '127.0.0.1',
    '$port',
    'localhost',
  };
  return hidden.where(text.contains).toSet();
}

void main() {
  late HttpServer server;
  late Uri base;
  late int port;
  late List<String> unexpected;
  late InMemoryUploadStateStore store;

  /// Answers a request the scenario did not expect at once, and keeps it for the test to
  /// fail on, so that it never waits for a timeout.
  Future<void> refuse(HttpRequest request) async {
    unexpected.add('${request.method} ${request.uri.path}');
    request.response.statusCode = 501;
    await request.response.close();
  }

  /// Starts a loopback server that speaks the happy path and hands the rest to [onPatch]
  /// and [onCheck].
  Future<void> serve({_Handler? onPatch, _Handler? onCheck}) async {
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    port = server.port;
    base = Uri.parse('http://127.0.0.1:$port');
    server.listen((request) async {
      // An append is handed over unread: a handler decides how much of the body it takes.
      if (request.method == 'PATCH') {
        if (onPatch != null) return onPatch(request, const []);
        return refuse(request);
      }
      final body = await request.fold<List<int>>(
        [],
        (all, c) => all..addAll(c),
      );
      final path = request.uri.path;
      final known =
          path.endsWith('/blobs/check') ||
          (request.method == 'POST' && path == '/api/v1/uploads') ||
          (request.method == 'HEAD' && path == _uploadPath);
      if (!known) return refuse(request);
      if (path.endsWith('/blobs/check')) {
        if (onCheck != null) return onCheck(request, body);
        request.response
          ..headers.contentType = ContentType.json
          ..write(
            jsonEncode({
              'present': <Object>[],
              'absent': [_hash],
            }),
          );
      } else if (request.method == 'POST') {
        request.response
          ..statusCode = 201
          ..headers.set('location', _uploadPath)
          ..headers.set('upload-complete', '?0')
          ..headers.set('upload-offset', '0')
          ..headers.set('upload-limit', 'max-size=${_body.length}, max-age=60');
      } else if (request.method == 'HEAD') {
        request.response
          ..statusCode = 204
          ..headers.set('upload-offset', '0')
          ..headers.set('upload-complete', '?0')
          ..headers.set('upload-length', '${_body.length}')
          ..headers.set('upload-limit', 'max-size=${_body.length}, max-age=60');
      }
      await request.response.close();
    });
  }

  http.Client closing(http.Client client) {
    addTearDown(client.close);
    return client;
  }

  Future<UploadResult> upload({
    UploadSource? source,
    UploadStateStore? stateStore,
    Future<void>? cancel,
    Future<UploadSession> Function()? session,
    UploadTimeouts? timeouts,
  }) =>
      ResumableUploader(
        client: StubeClient(
          baseUrl: base,
          bearerToken: () => _token,
          httpClient: closing(uploadHttpClient()),
        ),
        store: stateStore ?? store,
        chunkBytes: _body.length,
        newIdempotencyKey: () => _idempotencyKey,
        session: session,
        timeouts: timeouts ?? UploadTimeouts(),
      ).upload(
        itemKey: 'item',
        blake3: _hash,
        size: _body.length,
        source: source ?? BytesSource(_body),
        cancel: cancel,
      );

  /// What nothing the call reports may contain: the token, the idempotency key, the
  /// upload path, the body bytes, anything the server said, and where the server is.
  void expectRedacted(UploadResult result, UploadFailureKind kind) {
    expect((result as UploadFailure).kind, kind);
    expect(
      _leaked(_everything(result), port),
      isEmpty,
      reason: 'a ${kind.name} failure',
    );
  }

  setUp(() {
    store = InMemoryUploadStateStore();
    unexpected = [];
    addTearDown(
      () => expect(unexpected, isEmpty, reason: 'unexpected requests'),
    );
  });

  /// A problem document stuffed with sentinels, and the token and body echoed back.
  Future<void> leakyProblem(HttpRequest request, List<int> given) async {
    final body = request.method == 'PATCH'
        ? (await request.fold<List<int>>(
            [],
            (all, c) => all..addAll(c),
          )).take(64).toList()
        : given;
    request.response
      ..statusCode = 500
      ..headers.contentType = ContentType('application', 'problem+json')
      ..headers.set('x-leak', _problemText)
      ..headers.set('x-echo-auth', request.headers.value('authorization') ?? '')
      ..write(
        jsonEncode({
          'type': 'urn:stube:problem:storage:full',
          'title': _problemText,
          'detail':
              '$_problemText ${request.headers.value('authorization')} '
              '${utf8.decode(body, allowMalformed: true)} ${request.uri}',
          'instance': _uploadPath,
          'status': 500,
        }),
      );
    await request.response.close();
  }

  group('the matcher', () {
    test('finds_a_body_leaked_in_each_of_the_shapes_a_failure_could_print', () {
      final leaks = {
        'as Dart prints a list': 'failed with $_prefix',
        'as a comma list': 'failed with ${_prefix.join(',')}',
        'as a spaced list': 'failed with ${_prefix.join(', ')}',
        'as base64': 'failed with ${base64.encode(_prefix)}',
        'as text': 'failed with $_bodyText',
        'the token': 'Bearer $_token',
        'the port': 'connect to 127.0.0.1:4242',
      };

      for (final MapEntry(:key, :value) in leaks.entries) {
        expect(_leaked(value, 4242), isNotEmpty, reason: key);
      }
      expect(_leaked('UploadFailure(network, retryable)', 4242), isEmpty);
    });

    test('prints_the_list_with_comma_and_space', () {
      expect('${[1, 2, 3]}', '[1, 2, 3]');
      expect('$_prefix', startsWith('[${_prefix.first}, ${_prefix[1]}'));
    });
  });

  group('over a real socket', () {
    test(
      'a_server_problem_full_of_sentinels_leaves_only_status_and_type',
      () async {
        await serve(onPatch: leakyProblem);

        final result = await upload();

        expectRedacted(result, UploadFailureKind.server);
        expect((result as UploadServerFailure).status, 500);
        expect(result.problemType, 'urn:stube:problem:storage:full');
      },
    );

    test('a_problem_on_the_creation_leaks_nothing', () async {
      await serve(onCheck: leakyProblem);

      expectRedacted(await upload(), UploadFailureKind.server);
    });

    test(
      'a_connection_reset_in_the_middle_of_the_body_leaks_nothing',
      () async {
        await serve(
          onPatch: (request, body) async {
            // Part of the body has come; the connection then drops under the sender.
            await request.first;
            final socket = await request.response.detachSocket();
            socket.destroy();
          },
        );

        expectRedacted(await upload(), UploadFailureKind.network);
      },
    );

    test('a_refused_connection_leaks_nothing', () async {
      await serve();
      await server.close(force: true);

      expectRedacted(await upload(), UploadFailureKind.network);
    });

    test('an_answer_that_never_comes_is_timed_out_and_leaks_nothing', () async {
      await serve(onPatch: (request, body) => Completer<void>().future);

      final result = await upload(
        timeouts: UploadTimeouts(
          request: const Duration(seconds: 5),
          chunkBase: const Duration(milliseconds: 50),
          chunkBytesPerSecond: 1 << 30,
          abortGrace: const Duration(milliseconds: 50),
        ),
      );

      expectRedacted(result, UploadFailureKind.timedOut);
    });

    test('a_cancel_in_flight_leaks_nothing', () async {
      final cancel = Completer<void>();
      await serve(
        onPatch: (request, body) {
          cancel.complete();
          return Completer<void>().future;
        },
      );

      final result = await upload(cancel: cancel.future);

      expectRedacted(result, UploadFailureKind.cancelled);
    });

    test('an_answer_outside_the_protocol_leaks_nothing', () async {
      await serve(
        onCheck: (request, body) async {
          request.response
            ..headers.contentType = ContentType.json
            ..headers.set('x-leak', _problemText)
            ..write(jsonEncode({'present': _problemText, 'token': _token}));
          await request.response.close();
        },
      );

      expectRedacted(await upload(), UploadFailureKind.contractViolation);
    });

    test('a_refused_token_with_an_unknown_session_leaks_nothing', () async {
      await serve(
        onCheck: (request, body) async {
          request.response
            ..statusCode = 401
            ..headers.contentType = ContentType('application', 'problem+json')
            ..write(
              jsonEncode({
                'type': 'urn:stube:problem:unauthenticated',
                'title': _problemText,
                'detail': request.headers.value('authorization'),
                'status': 401,
              }),
            );
          await request.response.close();
        },
      );

      final result = await upload(
        session: () async => throw StateError('$_token $_problemText'),
      );

      expectRedacted(result, UploadFailureKind.sessionUnavailable);
    });

    test('a_store_that_fails_with_the_path_and_token_leaks_nothing', () async {
      await serve();

      final result = await upload(stateStore: _BrokenStore());

      expectRedacted(result, UploadFailureKind.stateUnavailable);
    });

    test('a_source_that_fails_with_the_bytes_and_path_leaks_nothing', () async {
      await serve();

      final result = await upload(
        source: _FailingSource(
          StateError('$_bodyText $_uploadPath $_token $_problemText'),
        ),
      );

      expectRedacted(result, UploadFailureKind.sourceUnreadable);
    });

    test('a_source_that_changed_leaks_nothing', () async {
      await serve();

      final result = await upload(source: _ShortSource(_body.sublist(1)));

      expectRedacted(result, UploadFailureKind.sourceChanged);
    });
  });
}

class _BrokenStore implements UploadStateStore {
  Never _fail() =>
      throw StateError('$_token $_uploadPath $_bodyText $_problemText');

  @override
  Future<UploadState?> load(String itemKey) async => _fail();

  @override
  Future<void> save(String itemKey, UploadState state) async => _fail();

  @override
  Future<void> clear(String itemKey) async => _fail();
}

class _FailingSource implements UploadSource {
  _FailingSource(this.error);

  final Object error;

  @override
  Stream<List<int>> open(int offset, int length) => Stream.error(error);
}

class _ShortSource implements UploadSource {
  _ShortSource(this.bytes);

  final List<int> bytes;

  @override
  Stream<List<int>> open(int offset, int length) => Stream.value(bytes);
}
