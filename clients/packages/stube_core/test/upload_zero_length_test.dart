import 'dart:async';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/src/upload/exchange.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';
import 'support/held_store.dart';
import 'support/manual_timers.dart';

final _hash = 'ab' * 32;

/// A source that says nothing: it is counted when opened and [build] is the stream.
class _Silent implements UploadSource {
  _Silent(this.build);

  final Stream<List<int>> Function() build;
  var opens = 0;

  @override
  Stream<List<int>> open(int offset, int length) {
    opens++;
    return build();
  }
}

void main() {
  late FakeUploadServer server;
  late ManualTimers timers;

  /// A zero-byte upload over a transport that reads every body to its end, with a clock
  /// that never moves: only the end of the body can finish the call.
  Future<UploadResult> empty(UploadSource source) async {
    Object? uncaught;
    final result = Completer<UploadResult>();
    unawaited(
      runZonedGuarded(() async {
        result.complete(
          await ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'tok',
              httpClient: server.client,
            ),
            store: HeldStore(),
            chunkBytes: 10,
            newIdempotencyKey: () => 'key',
            timers: timers.call,
          ).upload(itemKey: 'item', blake3: _hash, size: 0, source: source),
        );
      }, (error, _) => uncaught = error),
    );
    final r = await Future.any([
      result.future,
      pumpEventQueue(times: 300).then((_) => null),
    ]);
    expect(uncaught, isNull);
    expect(r, isNotNull, reason: 'the call ends without time moving on');
    return r!;
  }

  setUp(() {
    server = FakeUploadServer();
    timers = ManualTimers();
  });

  void expectOneEmptyAppend(UploadResult result) {
    expect(result, isA<UploadCompleted>());
    final patch = server.requests('PATCH').single;
    expect(patch.body, isEmpty);
    expect(
      (patch.headers['upload-offset'], patch.headers['upload-complete']),
      ('0', '?1'),
    );
    expect(server.requests('HEAD'), isEmpty);
  }

  test('a_zero_byte_upload_from_a_source_that_closes_without_data', () async {
    final source = _Silent(Stream<List<int>>.empty);

    expectOneEmptyAppend(await empty(source));

    expect(source.opens, 0, reason: 'there is nothing to read');
  });

  test('a_zero_byte_upload_from_a_source_that_never_closes', () async {
    final controller = StreamController<List<int>>();
    addTearDown(() => unawaited(controller.close()));
    final source = _Silent(() => controller.stream);

    expectOneEmptyAppend(await empty(source));

    expect(source.opens, 0);
  });

  test('a_zero_length_body_ends_at_once_and_is_handed_over_once', () async {
    final source = _Silent(Stream<List<int>>.empty);
    final guard = SourceGuard();
    var handedOver = 0;
    var progress = 0;
    guard.onHandedOver = () => handedOver++;
    guard.onProgress = () => progress++;

    final chunks = await guard
        .bind(source, 0, 0)
        .toList()
        .timeout(const Duration(seconds: 5));

    expect(chunks, isEmpty);
    expect(handedOver, 1);
    expect(progress, 1, reason: 'the transport pulled the body');
    expect(guard.failure, isNull);
    expect(source.opens, 0);
  });
}
