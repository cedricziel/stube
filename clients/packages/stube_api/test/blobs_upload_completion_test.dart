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
}
