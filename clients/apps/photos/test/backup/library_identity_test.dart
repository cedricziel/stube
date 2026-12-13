import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_identity.dart';

AndroidMediaIdentity _android({
  String volume = 'external_primary',
  String version = 'v-1234',
  String mediaId = '1001',
}) => AndroidMediaIdentity(volume: volume, version: version, mediaId: mediaId);

LibraryIdentity _parseAndroid(String text) =>
    LibraryIdentity.parse(text, platform: LibraryPlatform.android);

Object? _thrown(void Function() body) {
  try {
    body();
  } on Object catch (e) {
    return e;
  }
  return null;
}

void main() {
  group('android', () {
    test('android_identity_round_trips_canonically', () {
      final identity = _android();

      expect(identity.canonical, 'a1:external_primary:v-1234:1001');
      final parsed = _parseAndroid(identity.canonical);
      expect(parsed, isA<AndroidMediaIdentity>());
      expect(parsed, identity);
      expect(parsed.hashCode, identity.hashCode);
      expect(parsed.canonical, identity.canonical);
    });

    test('components_containing_colons_and_percent_round_trip', () {
      final identity = _android(
        volume: 'sd:card/1 %41',
        version: 'v:1:2 é€😀',
        mediaId: '42',
      );

      final text = identity.canonical;
      expect(text.split(':'), hasLength(4), reason: 'a colon never leaks');
      expect(text.contains(' '), isFalse);
      expect(text.contains('é'), isFalse);
      final parsed = _parseAndroid(text) as AndroidMediaIdentity;
      expect(parsed.volume, 'sd:card/1 %41');
      expect(parsed.version, 'v:1:2 é€😀');
      expect(parsed.mediaId, '42');
      expect(parsed, identity);
    });

    test('same_media_id_on_two_volumes_differs', () {
      final primary = _android();
      final card = _android(volume: '1A2B-3C4D');

      expect(primary, isNot(card));
      expect(primary.canonical, isNot(card.canonical));
    });

    test('same_media_id_under_two_versions_differs', () {
      final before = _android(version: 'v-1');
      final after = _android(version: 'v-2');

      expect(before, isNot(after));
      expect(before.canonical, isNot(after.canonical));
    });

    test('media_id_at_signed_64_bit_max_is_accepted', () {
      const max = '9223372036854775807';
      final identity = _android(mediaId: max);

      expect(identity.canonical, endsWith(':$max'));
      expect(_parseAndroid(identity.canonical), identity);
    });

    test('media_id_above_signed_64_bit_max_is_rejected', () {
      for (final id in [
        '9223372036854775808',
        '9223372036854775810',
        '9999999999999999999',
        '10000000000000000000',
      ]) {
        expect(() => _android(mediaId: id), throwsArgumentError, reason: id);
        expect(
          () => _parseAndroid('a1:vol:ver:$id'),
          throwsFormatException,
          reason: id,
        );
      }
    });

    test('overlong_media_id_is_rejected', () {
      final id = '1' * 30;

      expect(() => _android(mediaId: id), throwsArgumentError);
      expect(() => _parseAndroid('a1:vol:ver:$id'), throwsFormatException);
    });

    test('non_ascii_digits_in_media_id_are_rejected', () {
      // Arabic-Indic three and fullwidth three, raw and percent-encoded.
      for (final id in ['٣', '３', '1٣', '１２']) {
        expect(() => _android(mediaId: id), throwsArgumentError, reason: id);
        expect(
          () => _parseAndroid('a1:vol:ver:$id'),
          throwsFormatException,
          reason: 'raw $id',
        );
        expect(
          () => _parseAndroid('a1:vol:ver:${Uri.encodeComponent(id)}'),
          throwsFormatException,
          reason: 'encoded $id',
        );
      }
    });

    test('malformed_android_identities_are_rejected', () {
      const malformed = {
        'wrong tag': 'a2:vol:ver:1',
        'upper-case tag': 'A1:vol:ver:1',
        'no tag': 'vol:ver:1:1',
        'too few parts': 'a1:vol:1',
        'too many parts': 'a1:vol:ver:1:1',
        'empty text': '',
        'empty volume': 'a1::ver:1',
        'empty version': 'a1:vol::1',
        'empty id': 'a1:vol:ver:',
        'lower-case hex': 'a1:vol:v%3a1:1',
        'needlessly encoded': 'a1:v%6Fl:ver:1',
        'raw space': 'a1:vol:v er:1',
        'raw non-ascii': 'a1:vol:vér:1',
        'broken escape': 'a1:vol:v%zz:1',
        'dangling percent': 'a1:vol:ver%:1',
        'invalid utf-8': 'a1:vol:%FF:1',
        'zero id': 'a1:vol:ver:0',
        'leading zeros': 'a1:vol:ver:007',
        'negative id': 'a1:vol:ver:-5',
        'signed id': 'a1:vol:ver:+5',
        'fractional id': 'a1:vol:ver:1.5',
        'non-numeric id': 'a1:vol:ver:abc',
        'non-ascii digits': 'a1:vol:ver:١٢',
        'encoded id': 'a1:vol:ver:%31',
      };
      for (final entry in malformed.entries) {
        expect(
          () => _parseAndroid(entry.value),
          throwsFormatException,
          reason: entry.key,
        );
      }
    });
  });

  group('ios', () {
    test('ios_identity_is_the_local_identifier_unchanged', () {
      const id = '9F0A1B2C-3D4E-5F60-7182-93A4B5C6D7E8/L0/001';
      final identity = LibraryIdentity.parse(id, platform: LibraryPlatform.ios);

      expect(identity, isA<IosAssetIdentity>());
      expect(identity.canonical, id);
      expect(identity, IosAssetIdentity(id));
      expect(identity.hashCode, IosAssetIdentity(id).hashCode);
    });

    test('ios_identity_is_never_parsed_as_a_tuple', () {
      for (final id in ['a1:one:two:3', 'a1:x', 'a1:', 'A:B:C:D', '%41']) {
        final identity = LibraryIdentity.parse(
          id,
          platform: LibraryPlatform.ios,
        );
        expect(identity, IosAssetIdentity(id), reason: id);
        expect(identity.canonical, id);
      }
      expect(
        () => LibraryIdentity.parse('', platform: LibraryPlatform.ios),
        throwsFormatException,
      );
      expect(() => IosAssetIdentity(''), throwsArgumentError);
      // The same text is a different identity on each platform.
      expect(
        IosAssetIdentity('a1:vol:ver:1'),
        isNot(_parseAndroid('a1:vol:ver:1')),
      );
    });
  });

  group('contract', () {
    test('no_android_identity_without_volume_and_version', () {
      expect(() => _android(volume: ''), throwsArgumentError);
      expect(() => _android(version: ''), throwsArgumentError);
      for (final id in ['', '0', '01', '-1', '+1', '1.0', 'x']) {
        expect(() => _android(mediaId: id), throwsArgumentError, reason: id);
      }
    });

    test('identity_currency_is_current_stale_or_unavailable', () {
      final identity = _android(version: 'v-2');

      expect(identity.currency('v-2'), IdentityCurrency.current);
      expect(identity.currency('v-3'), IdentityCurrency.stale);
      expect(identity.currency(null), IdentityCurrency.unavailable);
    });

    test('empty_current_version_is_unavailable', () {
      expect(_android().currency(''), IdentityCurrency.unavailable);
      expect(
        _android(version: 'v-1').currency(''),
        IdentityCurrency.unavailable,
      );
    });

    test('identity_errors_name_no_component', () {
      const secrets = [
        'SENTINEL-VOLUME',
        'SENTINEL-VERSION',
        'SENTINEL-ID',
        'SENTINEL-LOCAL',
      ];
      final failures = <Object?>[
        _thrown(
          () =>
              _parseAndroid('a1:SENTINEL-VOLUME:SENTINEL-VERSION:SENTINEL-ID'),
        ),
        _thrown(() => _parseAndroid('a9:SENTINEL-VOLUME:SENTINEL-VERSION:1')),
        _thrown(
          () => _parseAndroid('a1:SENTINEL-VOLUME:%zz-SENTINEL-VERSION:1'),
        ),
        _thrown(() => _android(volume: '', version: 'SENTINEL-VERSION')),
        _thrown(
          () => _android(volume: 'SENTINEL-VOLUME', mediaId: 'SENTINEL-ID'),
        ),
        _thrown(() => _android(version: '', mediaId: 'SENTINEL-ID')),
        _thrown(() => IosAssetIdentity('').canonical),
      ];
      for (final failure in failures) {
        expect(failure, isNotNull);
        for (final secret in secrets) {
          expect('$failure', isNot(contains(secret)));
        }
        if (failure is FormatException) {
          expect(failure.source, isNull);
          expect(failure.message, 'invalid library identity');
        }
      }

      final identity = _android(
        volume: 'SENTINEL-VOLUME',
        version: 'SENTINEL-VERSION',
        mediaId: '777',
      );
      final ios = IosAssetIdentity('SENTINEL-LOCAL');
      for (final text in ['$identity', '$ios']) {
        for (final secret in [...secrets, '777']) {
          expect(text, isNot(contains(secret)));
        }
      }
    });
  });
}
