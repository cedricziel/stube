import 'dart:async';
import 'dart:typed_data';

import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

final _hash = 'ab' * 32;
final _bytes = Uint8List.fromList(List.generate(10, (i) => i + 1));

void main() {
  late FakeUploadServer server;
  late InMemoryUploadStateStore store;
  late BytesSource source;
  late List<ChunkHandoffRequest> handed;
  UploadFailure answer = const UploadFailed(UploadFailureKind.busy);
  Object? thrown;

  ResumableUploader uploader({int chunkBytes = 4}) => ResumableUploader(
    client: StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: AbortAwareClient(server.client),
    ),
    store: store,
    chunkBytes: chunkBytes,
    newIdempotencyKey: () => 'key-1',
    handoff: (chunk) async {
      handed.add(chunk);
      if (thrown != null) throw thrown!;
      return answer;
    },
  );

  Future<UploadResult> run(ResumableUploader u) =>
      u.upload(itemKey: 'item', blake3: _hash, size: 10, source: source);

  List<Seen> creations() => server
      .requests('POST')
      .where((r) => r.path == '/api/v1/uploads')
      .toList();

  setUp(() {
    server = FakeUploadServer();
    store = InMemoryUploadStateStore();
    source = BytesSource(_bytes);
    handed = [];
    answer = const UploadFailed(UploadFailureKind.busy);
    thrown = null;
  });

  test(
    'the_append_is_offered_to_the_handoff_and_dart_sends_no_patch',
    () async {
      final result = await run(uploader());

      expect(result, isA<UploadFailed>());
      expect((result as UploadFailed).kind, UploadFailureKind.busy);
      expect(server.requests('PATCH'), isEmpty);
      expect(
        creations(),
        hasLength(1),
        reason: 'creation stays the uploader\'s',
      );
      expect(handed, hasLength(1));
      expect(handed.single.itemKey, 'item');
      expect(handed.single.path, startsWith('/api/v1/uploads/'));
      expect(
        (handed.single.offset, handed.single.length, handed.single.last),
        (0, 4, false),
      );
      expect(
        source.opens,
        isEmpty,
        reason: 'the bytes are the handoff\'s to read',
      );
      expect(handed.single.source, same(source));
    },
  );

  test(
    'the_saved_state_is_kept_so_the_next_call_resumes_the_same_upload',
    () async {
      await run(uploader());
      final saved = await store.load('item');
      expect(saved?.uploadPath, isNotNull);

      await run(uploader());
      expect(creations(), hasLength(1), reason: 'no second upload');
      expect(
        server.requests('HEAD'),
        hasLength(1),
        reason: 'the offset comes from HEAD',
      );
      expect(handed, hasLength(2));
      expect(await store.load('item'), saved);
    },
  );

  test('the_handoff_is_offered_the_offset_the_server_reports', () async {
    await run(uploader());
    final id = uploadId(1);
    server.seed(
      id,
      key: 'key-1',
      blake3: _hash,
      length: 10,
      stored: _bytes.sublist(0, 6),
    );

    await run(uploader());
    final second = handed.last;
    expect((second.offset, second.length, second.last), (6, 4, true));
  });

  test('a_failure_the_handoff_returns_is_reported_as_it_is', () async {
    answer = const UploadFailed(UploadFailureKind.forbidden);
    final result = await run(uploader());
    expect((result as UploadFailed).kind, UploadFailureKind.forbidden);
  });

  test('a_handoff_that_took_the_append_ends_the_call_as_handed_over', () async {
    answer = const UploadFailed(UploadFailureKind.handedOver);

    final result = await run(uploader());

    expect((result as UploadFailed).kind, UploadFailureKind.handedOver);
    expect(result.retryable, isTrue);
    expect(server.requests('PATCH'), isEmpty);
    expect(await store.load('item'), isNotNull, reason: 'nothing is cleared');
  });

  test(
    'an_upload_that_holds_every_byte_is_completed_by_dart_not_handed_over',
    () async {
      server.seed(
        uploadId(1),
        key: 'key-1',
        blake3: _hash,
        length: 10,
        stored: _bytes,
      );
      await store.save(
        'item',
        UploadState(
          blake3: _hash,
          size: 10,
          idempotencyKey: 'key-1',
          uploadPath: '/api/v1/uploads/${uploadId(1)}',
        ),
      );

      final result = await run(uploader());

      expect(handed, isEmpty);
      expect(result, isA<UploadCompleted>());
    },
  );

  for (final kind in [
    UploadFailureKind.network,
    UploadFailureKind.timedOut,
    UploadFailureKind.offsetMismatch,
    UploadFailureKind.busy,
    UploadFailureKind.handedOver,
  ]) {
    test('a_handoff_answer_of_${kind.name}_is_final_for_the_call', () async {
      answer = UploadFailed(kind);

      final result = await run(uploader());

      expect((result as UploadFailed).kind, kind);
      expect(handed, hasLength(1), reason: 'the handoff is never asked twice');
      expect(creations(), hasLength(1));
      expect(server.requests('HEAD'), isEmpty);
    });
  }

  test('a_handoff_that_says_the_upload_is_gone_ends_the_call_and_the_next_one_starts_anew', () async {
    answer = const UploadFailed(UploadFailureKind.uploadGone);

    final result = await run(uploader());

    expect((result as UploadFailed).kind, UploadFailureKind.uploadGone);
    expect(handed, hasLength(1), reason: 'no start over inside the call');
    expect(creations(), hasLength(1), reason: 'no new upload inside the call');
    expect(
      await store.load('item'),
      isNull,
      reason: 'the saved upload is forgotten',
    );

    answer = const UploadFailed(UploadFailureKind.busy);
    await run(uploader());

    expect(
      creations(),
      hasLength(2),
      reason: 'the next call creates a new upload',
    );
    expect(handed, hasLength(2));
  });

  test('a_cancel_before_the_offer_hands_nothing_over', () async {
    final result = await uploader().upload(
      itemKey: 'item',
      blake3: _hash,
      size: 10,
      source: source,
      cancel: Future<void>.value(),
    );

    expect((result as UploadFailed).kind, UploadFailureKind.cancelled);
    expect(handed, isEmpty);
    expect(server.requests('PATCH'), isEmpty);
  });

  test(
    'a_cancel_while_the_handoff_works_ends_the_call_as_cancelled_not_busy',
    () async {
      final cancel = Completer<void>();
      final slow = Completer<UploadFailure>();
      final u = ResumableUploader(
        client: StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: AbortAwareClient(server.client),
        ),
        store: store,
        chunkBytes: 4,
        newIdempotencyKey: () => 'key-1',
        handoff: (chunk) {
          handed.add(chunk);
          cancel.complete();
          return slow.future;
        },
      );

      final result = await u.upload(
        itemKey: 'item',
        blake3: _hash,
        size: 10,
        source: source,
        cancel: cancel.future,
      );

      expect((result as UploadFailed).kind, UploadFailureKind.cancelled);
      expect(handed, hasLength(1));
      expect(await store.load('item'), isNotNull, reason: 'nothing is cleared');
      slow.complete(const UploadFailed(UploadFailureKind.busy));
    },
  );

  test('a_handoff_that_throws_is_busy_and_nothing_is_cleared', () async {
    thrown = StateError('journal not writable');
    final result = await run(uploader());
    expect((result as UploadFailed).kind, UploadFailureKind.busy);
    expect(await store.load('item'), isNotNull);
    expect(server.requests('PATCH'), isEmpty);
  });

  test('without_a_handoff_the_uploader_sends_as_before', () async {
    final plain = ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: AbortAwareClient(server.client),
      ),
      store: store,
      chunkBytes: 10,
      newIdempotencyKey: () => 'key-1',
    );
    final result = await run(plain);
    expect(result, isA<UploadCompleted>());
    expect(server.requests('PATCH'), hasLength(1));
  });
}
