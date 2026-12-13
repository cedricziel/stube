import 'dart:convert';

import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

void main() {
  final present = 'ab' * 32;
  final absent = 'cd' * 32;

  group('blob check', () {
    test('the request serializes to {"hashes":[...]}', () {
      final request = BlobCheckRequest(hashes: [present, absent]);

      expect(request.toJson(), {
        'hashes': [present, absent],
      });
      expect(jsonEncode(request.toJson()), '{"hashes":["$present","$absent"]}');
    });

    test('the response parses present with expires_at and absent', () {
      final response = BlobCheckResponse.fromJson({
        'present': [
          {'blake3': present, 'expires_at': '2030-01-02T03:04:05Z'},
        ],
        'absent': [absent],
      });

      expect(response.present, hasLength(1));
      expect(response.present.single.blake3, present);
      expect(
        response.present.single.expiresAt,
        DateTime.utc(2030, 1, 2, 3, 4, 5),
      );
      expect(response.absent, [absent]);
    });
  });
}
