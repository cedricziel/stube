import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/photo_manager_platform.dart';

import '../test/ios_library_fixture_check.dart';
import '../test/limited_library_validation_platform.dart';

const _fixtureHashes = String.fromEnvironment(
  'STUBE_IOS_LIMITED_FIXTURE_SHA256',
);

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('ios_limited_library_matches_exact_known_fixtures', (_) async {
    var state = 'unavailable';
    var count = 0;
    var fixturesMatch = false;
    var completed = false;

    try {
      if (!Platform.isIOS) {
        state = 'unsupported';
        throw const _ValidationUnavailable();
      }
      final source = PhotoManagerLibrarySource(
        const LimitedLibraryValidationPlatform(PhotoManagerPlatform()),
      );
      final access = await source.access();
      state = _stateName(access);

      // Limited selection is the only mode in which this validation enumerates.
      if (access == LibraryAccess.limited) {
        final expected = _parseHashes(_fixtureHashes);
        final assets = await source.assets().toList();
        count = assets.length;
        fixturesMatch = matchesExactFixtureIds(
          assets.map((asset) => asset.localId),
          expected,
        );
      }
      completed = true;
    } on _ValidationUnavailable {
      // Unsupported host is reported as an aggregate state below.
    } on Object {
      // Do not surface platform messages, identifiers, names, paths or traces.
      state = 'error';
    }

    // This is the complete validation output. Never print asset data or errors.
    // ignore: avoid_print
    print(
      'library_validation state=$state count=$count '
      'fixtures=${fixturesMatch ? 'matched' : 'not_matched'}',
    );
    expect(completed && state == 'limited' && fixturesMatch, isTrue);
  });
}

final class _ValidationUnavailable implements Exception {
  const _ValidationUnavailable();
}

List<String> _parseHashes(String value) {
  if (value.isEmpty) return const [];
  return value.split(',');
}

String _stateName(LibraryAccess access) => switch (access) {
  LibraryAccess.full => 'full',
  LibraryAccess.limited => 'limited',
  LibraryAccess.denied => 'denied',
  LibraryAccess.restricted => 'restricted',
  LibraryAccess.notDetermined => 'not_determined',
};
