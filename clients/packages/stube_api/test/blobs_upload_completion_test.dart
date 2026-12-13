import 'dart:convert';

import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

void main() {
  final blake3 = 'ab' * 32;

  group('blob upload completion', () {
    test('parses a completion with a media type', () {
      final completion = BlobUploadCompletion.fromJson({
        'upload_id': '0195f3a0-0000-7000-8000-000000000001',
        'blake3': blake3,
        'sha256': 'LCa0a2j/xo/5m0U8HTBBNBNCLXBkg7+g+YpeiGJm564=',
        'size': 11,
        'media_type': 'image/jpeg',
        'claim_expires_at': '2030-01-02T03:04:05Z',
      });

      expect(completion.uploadId, '0195f3a0-0000-7000-8000-000000000001');
      expect(completion.blake3, blake3);
      expect(completion.size, 11);
      expect(completion.mediaType, 'image/jpeg');
      expect(completion.claimExpiresAt, DateTime.utc(2030, 1, 2, 3, 4, 5));
    });

    test('a null media type reads as null and is left out when written', () {
      final completion = BlobUploadCompletion.fromJson({
        'upload_id': '0195f3a0-0000-7000-8000-000000000001',
        'blake3': blake3,
        'sha256': 'LCa0a2j/xo/5m0U8HTBBNBNCLXBkg7+g+YpeiGJm564=',
        'size': 0,
        'media_type': null,
        'claim_expires_at': '2030-01-02T03:04:05Z',
      });

      expect(completion.mediaType, isNull);
      expect(completion.toJson().containsKey('media_type'), isFalse);
    });
  });

  group('the body of a real append completion', () {
    // Captured from `PATCH /api/v1/uploads/{id}` with `Upload-Complete: ?1`.
    const captured =
        '{"blake3":"ea8f163db38682925e4491c5e58d4bb3506ef8c14eb78a86e908c5624a67200f",'
        '"claim_expires_at":"2026-12-14T14:51:49.19109Z","media_type":null,'
        '"sha256":"LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=","size":5,'
        '"upload_id":"01a26fe3-7c2b-77f5-aff5-40e925a7ea9a"}';

    test('decodes', () {
      final completion = BlobUploadCompletion.fromJson(
        jsonDecode(captured) as Map<String, dynamic>,
      );

      expect(completion.size, 5);
      expect(completion.mediaType, isNull);
      expect(
        completion.claimExpiresAt,
        DateTime.utc(2026, 12, 14, 14, 51, 49, 191, 90),
      );
    });

    test('the old compact array form does not decode', () {
      final legacy = jsonDecode(captured) as Map<String, dynamic>
        ..['claim_expires_at'] = [2026, 348, 14, 51, 15, 481361000, 0, 0, 0];

      expect(
        () => BlobUploadCompletion.fromJson(legacy),
        throwsA(isA<Error>()),
      );
    });
  });
}
