import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/abort_aware_client.dart';
import 'support/fake_upload_server.dart';

String _hash(int n) => n.toRadixString(16).padLeft(64, '0');

bool _check(Seen r) => r.path == '/api/v1/blobs/check';

bool _creation(Seen r) => r.method == 'POST' && r.path.endsWith('/uploads');

List<String> _sent(Seen r) =>
    ((jsonDecode(utf8.decode(r.body)) as Map)['hashes'] as List).cast();

http.StreamedResponse _problem(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => http.StreamedResponse(
  Stream.value(
    utf8.encode(jsonEncode({'type': type, 'title': 't', 'status': status})),
  ),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

http.StreamedResponse _json(Object body) => http.StreamedResponse(
  Stream.value(utf8.encode(jsonEncode(body))),
  200,
  headers: {'content-type': 'application/json'},
);

void main() {
  late FakeUploadServer server;
  late InMemoryUploadStateStore store;

  ResumableUploader uploader({
    Future<UploadSession> Function()? session,
    String? token = 'tok',
  }) {
    final http = AbortAwareClient(server.client);
    addTearDown(http.close);
    return ResumableUploader(
      client: StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => token,
        httpClient: http,
      ),
      store: store,
      chunkBytes: 4,
      newIdempotencyKey: () => 'key',
      session: session,
    );
  }

  setUp(() {
    server = FakeUploadServer();
    store = InMemoryUploadStateStore();
  });

  group('checkPresence', () {
    test('asks_once_for_all_hashes_in_order_and_sorts_the_answer', () async {
      server.present.addAll({_hash(2), _hash(4)});

      final result = await uploader().checkPresence([
        for (var i = 1; i <= 4; i++) _hash(i),
      ]);

      final checked = result as PresenceChecked;
      expect(server.seen.where(_check), hasLength(1));
      expect(server.seen, hasLength(1));
      expect(_sent(server.seen.single), [
        for (var i = 1; i <= 4; i++) _hash(i),
      ]);
      expect(checked.present.keys, unorderedEquals([_hash(2), _hash(4)]));
      expect(checked.present[_hash(2)], DateTime.utc(2030, 1, 2, 3, 4, 5));
      expect(checked.absent, {_hash(1), _hash(3)});
      expect(checked.covers(_hash(1)), isTrue);
      expect(checked.covers(_hash(9)), isFalse);
    });

    test('duplicates_are_sent_once', () async {
      final result = await uploader().checkPresence([
        _hash(1),
        _hash(2),
        _hash(1),
      ]);

      expect(result, isA<PresenceChecked>());
      expect(_sent(server.seen.single), [_hash(1), _hash(2)]);
    });

    test('a_thousand_distinct_hashes_are_one_request', () async {
      final all = [for (var i = 0; i < 1000; i++) _hash(i)];

      final result = await uploader().checkPresence([...all, ...all]);

      expect((result as PresenceChecked).absent, hasLength(1000));
      expect(server.seen, hasLength(1));
      expect(_sent(server.seen.single), all);
    });

    test(
      'more_than_a_thousand_or_a_malformed_hash_is_refused_locally',
      () async {
        final tooMany = [for (var i = 0; i < 1001; i++) _hash(i)];
        final bad = [
          [_hash(1), 'AB' * 32],
          [_hash(1), 'ab' * 31],
          [_hash(1), 'zz' * 32],
          [_hash(1), ''],
        ];

        for (final hashes in [tooMany, ...bad]) {
          final result = await uploader().checkPresence(hashes);

          expect(
            (result as PresenceFailed).failure.kind,
            UploadFailureKind.invalidInput,
          );
        }
        expect(server.seen, isEmpty);
      },
    );

    test('nothing_to_ask_sends_nothing', () async {
      final result = await uploader().checkPresence(const []);

      expect((result as PresenceChecked).present, isEmpty);
      expect(server.seen, isEmpty);
    });

    test('a_denied_check_is_forbidden_and_is_not_repeated', () async {
      server.intercept = (r) =>
          _check(r) ? _problem(403, 'urn:stube:problem:forbidden') : null;

      final result = await uploader().checkPresence([_hash(1)]);

      final failure = (result as PresenceFailed).failure;
      expect(failure.kind, UploadFailureKind.forbidden);
      expect(failure.retryable, isFalse);
      expect(server.seen, hasLength(1));
    });

    test('a_throttled_check_carries_the_retry_after', () async {
      for (final status in [429, 503]) {
        server.seen.clear();
        server.intercept = (r) => _check(r)
            ? _problem(
                status,
                'urn:stube:problem:rate-limited',
                headers: {'retry-after': '90'},
              )
            : null;

        final result = await uploader().checkPresence([_hash(1)]);

        final failure = (result as PresenceFailed).failure;
        expect(failure.retryable, isTrue, reason: '$status');
        expect(
          (failure as UploadServerFailure).retryAfter,
          const Duration(seconds: 90),
          reason: '$status',
        );
        expect(server.seen, hasLength(1));
      }
    });

    test(
      'a_refused_token_is_not_repeated_and_the_probe_says_what_is_left',
      () async {
        server.intercept = (r) => _check(r)
            ? _problem(401, 'urn:stube:problem:unauthenticated')
            : null;
        final expected = {
          UploadSession.alive: UploadFailureKind.authRetry,
          UploadSession.signedOut: UploadFailureKind.signInRequired,
        };

        for (final MapEntry(key: probe, value: kind) in expected.entries) {
          server.seen.clear();

          final result = await uploader(session: () async => probe)
              .checkPresence([_hash(1)]);

          expect((result as PresenceFailed).failure.kind, kind);
          expect(server.seen, hasLength(1));
        }
      },
    );

    test(
      'an_answer_that_does_not_account_for_every_hash_is_a_violation',
      () async {
        final answers = <Map<String, Object?>>[
          // One requested hash is missing from the answer.
          {
            'present': <Object?>[],
            'absent': [_hash(1)],
          },
          // A hash that was never asked about.
          {
            'present': [
              {'blake3': _hash(9), 'expires_at': '2030-01-02T03:04:05Z'},
            ],
            'absent': [_hash(1), _hash(2)],
          },
          // The same hash on both sides.
          {
            'present': [
              {'blake3': _hash(1), 'expires_at': '2030-01-02T03:04:05Z'},
            ],
            'absent': [_hash(1), _hash(2)],
          },
        ];

        for (final answer in answers) {
          server.intercept = (r) => _check(r) ? _json(answer) : null;

          final result = await uploader().checkPresence([_hash(1), _hash(2)]);

          expect(
            (result as PresenceFailed).failure.kind,
            UploadFailureKind.contractViolation,
            reason: '$answer',
          );
        }
      },
    );

    test('a_cancel_before_the_call_sends_nothing', () async {
      final result = await uploader().checkPresence([
        _hash(1),
      ], cancel: Future<void>.value());

      expect(
        (result as PresenceFailed).failure.kind,
        UploadFailureKind.cancelled,
      );
      expect(server.seen, isEmpty);
    });

    test(
      'a_cancel_while_the_check_is_in_flight_ends_it_as_cancelled',
      () async {
        final cancel = Completer<void>();
        final held = Completer<http.StreamedResponse>();
        server.intercept = (r) {
          Timer(const Duration(milliseconds: 20), cancel.complete);
          return held.future;
        };

        final result = await uploader().checkPresence([
          _hash(1),
        ], cancel: cancel.future);

        expect(
          (result as PresenceFailed).failure.kind,
          UploadFailureKind.cancelled,
        );
        expect(server.seen, hasLength(1));
      },
    );
  });

  group('upload with a known presence', () {
    final source = BytesSource(List.filled(4, 1));

    Future<UploadResult> upload(
      ResumableUploader up,
      int n, {
      PresenceChecked? known,
    }) => up.upload(
      itemKey: 'item',
      blake3: _hash(n),
      size: 4,
      source: source,
      presence: known,
    );

    test('a_hash_known_present_sends_neither_check_nor_bytes', () async {
      server.present.add(_hash(1));
      final up = uploader();
      final known = await up.checkPresence([_hash(1)]) as PresenceChecked;
      server.seen.clear();

      final result = await upload(up, 1, known: known);

      expect(result, isA<UploadAlreadyPresent>());
      expect(
        (result as UploadAlreadyPresent).claimExpiresAt,
        DateTime.utc(2030, 1, 2, 3, 4, 5),
      );
      expect(server.seen, isEmpty);
    });

    test('a_known_present_hash_clears_state_saved_for_the_item', () async {
      await store.save(
        'item',
        UploadState(idempotencyKey: 'old', blake3: _hash(1), size: 4),
      );
      server.present.add(_hash(1));
      final up = uploader();
      final known = await up.checkPresence([_hash(1)]) as PresenceChecked;

      await upload(up, 1, known: known);

      expect(await store.load('item'), isNull);
    });

    test('a_hash_known_absent_skips_the_check_and_uploads', () async {
      final up = uploader();
      final known = await up.checkPresence([_hash(1)]) as PresenceChecked;
      server.seen.clear();

      final result = await upload(up, 1, known: known);

      expect(result, isA<UploadCompleted>());
      expect(server.seen.where(_check), isEmpty);
      expect(server.seen.where(_creation), hasLength(1));
    });

    test(
      'an_answer_for_other_hashes_does_not_stand_in_for_the_check',
      () async {
        server.present.add(_hash(2));
        final up = uploader();
        final known = await up.checkPresence([_hash(1)]) as PresenceChecked;
        server.seen.clear();

        final result = await upload(up, 2, known: known);

        expect(result, isA<UploadAlreadyPresent>());
        expect(server.seen.where(_check), hasLength(1));
        expect(_sent(server.seen.where(_check).single), [_hash(2)]);
      },
    );
  });
}
