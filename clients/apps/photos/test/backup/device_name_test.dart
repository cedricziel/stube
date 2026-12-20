// The name Photos suggests for this phone's backup folder (mobile-apps 17.1): a model the
// platform may give, cleaned to what Files accepts, or a plain word for the platform. It reads
// nothing itself, so a test hands it what a platform could say.

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/device_folder_name.dart';
import 'package:photos/backup/device_name.dart';

void main() {
  group('a model the platform gave', () {
    test('is the suggestion, with its maker once', () {
      expect(
        suggestedDeviceName(
          manufacturer: 'Google',
          model: 'Pixel 8',
          platform: TargetPlatform.android,
        ),
        'Google Pixel 8',
      );
      expect(
        suggestedDeviceName(
          manufacturer: 'samsung',
          model: 'Samsung Galaxy S24',
          platform: TargetPlatform.android,
        ),
        'Samsung Galaxy S24',
        reason: 'a model that already starts with its maker is not repeated',
      );
    });

    test('a maker written in lower case is capitalised', () {
      expect(
        suggestedDeviceName(
          manufacturer: 'samsung',
          model: 'SM-S911B',
          platform: TargetPlatform.android,
        ),
        'Samsung SM-S911B',
      );
    });

    test('alone, without a maker', () {
      expect(
        suggestedDeviceName(model: 'iPad', platform: TargetPlatform.iOS),
        'iPad',
      );
    });

    test('is cleaned: whitespace, control characters and slashes', () {
      expect(
        suggestedDeviceName(
          manufacturer: '  Acme\u0000 ',
          model: 'Phone\t2 / Pro\\X\n',
          platform: TargetPlatform.android,
        ),
        'Acme Phone 2 Pro X',
      );
    });

    test('is put in NFC', () {
      expect(
        suggestedDeviceName(
          model: 'Cafe\u0301 phone',
          platform: TargetPlatform.android,
        ),
        'Caf\u00e9 phone',
      );
    });

    test('is cut to a length a folder can carry, whole characters only', () {
      final long = 'a${'🙂' * 100}';
      final name = suggestedDeviceName(
        model: long,
        platform: TargetPlatform.android,
      );

      expect(name.runes.length, lessThanOrEqualTo(60));
      expect(deviceFolderNameProblem(name), isNull);
      expect(name, name.trim());
      expect(
        RegExp(
          r'[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]',
        ).hasMatch(name),
        isFalse,
        reason: 'no half of a surrogate pair is left',
      );
    });
  });

  group('without a usable model the platform is named', () {
    for (final (platform, word) in [
      (TargetPlatform.android, 'Android device'),
      (TargetPlatform.iOS, 'iOS device'),
      (TargetPlatform.macOS, 'This device'),
      (TargetPlatform.windows, 'This device'),
      (TargetPlatform.linux, 'This device'),
      (TargetPlatform.fuchsia, 'This device'),
    ]) {
      test('$platform: $word', () {
        expect(suggestedDeviceName(platform: platform), word);
      });
    }

    for (final (label, model) in [
      ('empty', ''),
      ('blank', '   \t'),
      ('only slashes', '///'),
      ('only control characters', '\u0000\u0007\u001f'),
      ('only dots', '..'),
      ('a single dot', '.'),
    ]) {
      test('a model that is $label', () {
        expect(
          suggestedDeviceName(model: model, platform: TargetPlatform.iOS),
          'iOS device',
        );
      });
    }

    test('a maker without a model is not a name', () {
      expect(
        suggestedDeviceName(
          manufacturer: 'Google',
          platform: TargetPlatform.android,
        ),
        'Android device',
      );
    });

    test('the platform of the running phone is the default', () {
      expect(suggestedDeviceName(), isNotEmpty);
    });
  });

  test('whatever it is given, the suggestion passes the form\'s own rules', () {
    for (final model in [
      null,
      '',
      'Pixel 8',
      ' a ',
      '..',
      'x' * 400,
      '🙂' * 400,
      'a\u200b\u0085b',
      'a/b\\c',
      '\ufeffPixel',
    ]) {
      for (final platform in TargetPlatform.values) {
        final name = suggestedDeviceName(model: model, platform: platform);

        expect(name, isNotEmpty, reason: '$model');
        expect(name, name.trim(), reason: '$model');
        expect(deviceFolderNameProblem(name), isNull, reason: '$model');
      }
    }
  });

  group('the rules of a device folder name', () {
    test('accepts a plain name', () {
      expect(deviceFolderNameProblem('Pixel 8'), isNull);
    });

    test('refuses what the Files API refuses', () {
      expect(deviceFolderNameProblem('.'), isNotNull);
      expect(deviceFolderNameProblem('..'), isNotNull);
      expect(deviceFolderNameProblem('a/b'), isNotNull);
      expect(deviceFolderNameProblem(r'a\b'), isNotNull);
      expect(deviceFolderNameProblem('a\u0000b'), isNotNull);
      expect(deviceFolderNameProblem('a\u0085b'), isNotNull);
      expect(deviceFolderNameProblem('x' * 256), isNotNull);
      expect(deviceFolderNameProblem('x' * 255), isNull);
    });

    test('counts bytes, not characters', () {
      expect(deviceFolderNameProblem('é' * 128), isNotNull); // 256 bytes
      expect(deviceFolderNameProblem('é' * 127), isNull);
    });
  });
}
