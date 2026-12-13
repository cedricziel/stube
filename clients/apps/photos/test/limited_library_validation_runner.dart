import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'ios_library_fixture_check.dart';
import 'limited_library_validation_platform.dart';

final class LimitedLibraryValidationResult {
  const LimitedLibraryValidationResult({
    required this.state,
    required this.count,
    required this.fixtureSetMatches,
  });

  final String state;
  final int count;
  final bool fixtureSetMatches;

  bool get passed => state == 'limited' && fixtureSetMatches;
}

/// Reads only a pre-existing limited selection, then confirms permission again
/// after enumeration before returning a successful validation result.
Future<LimitedLibraryValidationResult> runLimitedLibraryValidation(
  PhotoLibraryPlatform platform,
  Iterable<String> expectedSha256,
) async {
  final source = PhotoManagerLibrarySource(
    LimitedLibraryValidationPlatform(platform),
  );
  try {
    var access = await source.access();
    if (access != LibraryAccess.limited) {
      return LimitedLibraryValidationResult(
        state: _stateName(access),
        count: 0,
        fixtureSetMatches: false,
      );
    }

    final assets = await source.assets().toList();
    final fixtureSetMatches = matchesExactFixtureIds(
      assets.map((asset) => asset.localId),
      expectedSha256,
    );
    access = await source.access();
    return LimitedLibraryValidationResult(
      state: _stateName(access),
      count: assets.length,
      fixtureSetMatches: fixtureSetMatches,
    );
  } on Object {
    return const LimitedLibraryValidationResult(
      state: 'error',
      count: 0,
      fixtureSetMatches: false,
    );
  }
}

String _stateName(LibraryAccess access) => switch (access) {
  LibraryAccess.full => 'full',
  LibraryAccess.limited => 'limited',
  LibraryAccess.denied => 'denied',
  LibraryAccess.restricted => 'restricted',
  LibraryAccess.notDetermined => 'not_determined',
};
