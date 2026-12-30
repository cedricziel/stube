// One set of rules for a device folder name: registration, the setup form and the suggested name
// ask the same function, so they cannot disagree. The file holding it has no Flutter import.

import 'dart:io';

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/device_folder_name.dart';
import 'package:photos/backup/device_name.dart';

import '../support/setup_words.dart';

/// Names at the edges of every rule, as they could be typed or suggested.
final _corpus = <String>[
  '',
  ' ',
  '\t',
  ' a',
  'a ',
  ' a ',
  '\u00a0a',
  '\ufeffa',
  'a',
  'Pixel 8',
  '.',
  '..',
  '...',
  '.a',
  'a.',
  'a/b',
  '/',
  r'a\b',
  r'\',
  'a\u0000b',
  'a\u0007b',
  'a\u001fb',
  'a\u007fb',
  'a\u0080b',
  'a\u0085b',
  'a\u009fb',
  'a\u00a0b',
  'a\u200bb',
  'x' * 255,
  'x' * 256,
  'é' * 127,
  'é' * 128,
  'a${'é' * 127}',
  'e\u0301' * 127, // 254 bytes once in NFC
  'e\u0301' * 128, // 256 bytes once in NFC, 384 as written
  '🙂' * 63,
  '🙂' * 64,
];

void main() {
  group('the rules', () {
    test('accept a plain name and a name of exactly 255 bytes', () {
      expect(isDeviceFolderName('Pixel 8'), isTrue);
      expect(isDeviceFolderName('x' * 255), isTrue);
      expect(isDeviceFolderName('a${'é' * 127}'), isTrue);
    });

    test('refuse an empty or untrimmed name, as registration always did', () {
      expect(isDeviceFolderName(''), isFalse);
      expect(isDeviceFolderName(' '), isFalse);
      expect(isDeviceFolderName(' Pixel'), isFalse);
      expect(isDeviceFolderName('Pixel '), isFalse);
      expect(isDeviceFolderName('\u00a0Pixel'), isFalse);
    });

    test('count bytes once in NFC', () {
      expect(isDeviceFolderName('é' * 128), isFalse);
      expect(isDeviceFolderName('e\u0301' * 127), isTrue);
      expect(isDeviceFolderName('e\u0301' * 128), isFalse);
    });

    test('name the fault, with the messages the form always showed', () {
      expect(
        deviceFolderNameProblem('x' * 256),
        'A name can be at most 255 bytes long.',
      );
      expect(deviceFolderNameProblem('..'), 'A name cannot be “.” or “..”.');
      expect(
        deviceFolderNameProblem('a/b'),
        'A name cannot contain “/” or “\\”.',
      );
      expect(
        deviceFolderNameProblem(r'a\b'),
        'A name cannot contain “/” or “\\”.',
      );
      expect(
        deviceFolderNameProblem('a\u0000b'),
        'A name cannot contain control characters.',
      );
      expect(deviceFolderNameProblem('Pixel 8'), isNull);
    });

    test('keep the order of the messages when several apply', () {
      // Too long wins over a slash, a slash over a control character.
      expect(
        deviceFolderNameProblem('${'x' * 256}/'),
        'A name can be at most 255 bytes long.',
      );
      expect(
        deviceFolderNameProblem('/\u0000'),
        'A name cannot contain “/” or “\\”.',
      );
    });
  });

  group('agreement', () {
    for (final name in _corpus) {
      final shown = name.runes.length > 12
          ? '${String.fromCharCodes(name.runes.take(12))}… (${name.runes.length})'
          : name.codeUnits.map((u) => u.toRadixString(16)).join(' ');
      test('registration, form and suggestion agree on $shown', () {
        final accepted = isDeviceFolderName(name);

        // Registration takes the name as it is: empty and untrimmed are refused.
        if (name.isEmpty || name != name.trim()) expect(accepted, isFalse);
        // Only the rules decide the rest: a name that is trimmed is accepted exactly when the
        // form would show no message for it.
        if (name.isNotEmpty && name == name.trim()) {
          expect(accepted, deviceFolderNameProblem(name) == null);
        }
        // The form trims first, then asks for the message.
        final trimmed = name.trim();
        if (trimmed.isNotEmpty) {
          expect(
            isDeviceFolderName(trimmed),
            deviceFolderNameProblem(trimmed) == null,
            reason: 'what the form accepts, registration accepts',
          );
        }
        // Whatever is suggested, registration takes.
        expect(
          isDeviceFolderName(
            suggestedDeviceName(model: name, platform: TargetPlatform.android),
          ),
          isTrue,
        );
      });
    }
  });

  test('the rules hold no Flutter import', () {
    final source = File('lib/backup/device_folder_name.dart')
        .readAsStringSync();

    expect(source, isNot(contains('package:flutter')));
    expect(source, isNot(contains('dart:ui')));
  });
}
