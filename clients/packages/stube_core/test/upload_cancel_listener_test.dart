import 'dart:async';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;

/// A cancel future that counts everything that listens to it.
class _CountingFuture implements Future<void> {
  final _done = Completer<void>();
  var listeners = 0;

  void cancel() => _done.complete();

  @override
  Future<R> then<R>(
    FutureOr<R> Function(void value) onValue, {
    Function? onError,
  }) {
    listeners++;
    return _done.future.then(onValue, onError: onError);
  }

  @override
  Future<void> catchError(Function onError, {bool Function(Object)? test}) {
    listeners++;
    return _done.future.catchError(onError, test: test);
  }

  @override
  Future<void> whenComplete(FutureOr<void> Function() action) {
    listeners++;
    return _done.future.whenComplete(action);
  }

  @override
  Stream<void> asStream() {
    listeners++;
    return _done.future.asStream();
  }

  @override
  Future<void> timeout(
    Duration timeLimit, {
    FutureOr<void> Function()? onTimeout,
  }) {
    listeners++;
    return _done.future.timeout(timeLimit, onTimeout: onTimeout);
  }
}

void main() {
  test('one_listener_on_the_callers_cancel_for_a_whole_call', () async {
    final server = FakeUploadServer();
    var patches = 0;
    server.intercept = (r) {
      // The second append is lost on the way: a recovery by `HEAD` follows.
      if (r.method == 'PATCH' && ++patches == 2) {
        throw http.ClientException('lost');
      }
      return null;
    };
    final cancel = _CountingFuture();
    final bytes = Uint8List.fromList(List.generate(30, (i) => i + 1));

    final result =
        await ResumableUploader(
          client: StubeClient(
            baseUrl: Uri.parse('https://home.example.org'),
            bearerToken: () => 'tok',
            httpClient: AbortAwareClient(server.client),
          ),
          store: InMemoryUploadStateStore(),
          chunkBytes: 10,
          newIdempotencyKey: () => 'key',
        ).upload(
          itemKey: 'item',
          blake3: _hash,
          size: 30,
          source: BytesSource(bytes),
          cancel: cancel,
        );

    expect(result, isA<UploadCompleted>());
    expect(
      server.requests('PATCH'),
      hasLength(4),
      reason: 'three chunks and a resend',
    );
    expect(server.requests('HEAD'), hasLength(1), reason: 'one recovery');
    expect(cancel.listeners, 1);
  });
}
