import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:photos/backup/photo_manager_platform.dart';

import '../test/limited_library_validation_runner.dart';

const _fixtureHashes = String.fromEnvironment(
  'STUBE_IOS_LIMITED_FIXTURE_SHA256',
);

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('ios_limited_library_matches_exact_known_fixtures', (_) async {
    var state = 'unavailable';
    var count = 0;
    var fixturesMatch = false;
    var passed = false;
    var completed = false;

    try {
      if (!Platform.isIOS) {
        state = 'unsupported';
        throw const _ValidationUnavailable();
      }
      final result = await runLimitedLibraryValidation(
        const PhotoManagerPlatform(),
        _parseHashes(_fixtureHashes),
      );
      state = result.state;
      count = result.count;
      fixturesMatch = result.fixtureSetMatches;
      passed = result.passed;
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
      'fixtures=${fixturesMatch ? 'matched' : 'not_matched'} '
      'result=${passed ? 'passed' : 'failed'}',
    );
    expect(completed && passed, isTrue);
  });
}

final class _ValidationUnavailable implements Exception {
  const _ValidationUnavailable();
}

List<String> _parseHashes(String value) {
  if (value.isEmpty) return const [];
  return value.split(',');
}
