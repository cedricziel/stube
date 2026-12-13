import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'limited_library_validation_platform.dart';
import 'limited_library_validation_runner.dart';

final class _ChangingPermissionPlatform implements PhotoLibraryPlatform {
  _ChangingPermissionPlatform(this.states);

  final List<PlatformPermission> states;
  var permissionReads = 0;
  var pageReads = 0;

  @override
  Future<PlatformPermission> permission() async => states[permissionReads++];

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    pageReads++;
    return const [];
  }
}

final class _PermissionChangesDuringFinalPage implements PhotoLibraryPlatform {
  var current = PlatformPermission.limited;
  var permissionReads = 0;
  var pageReads = 0;

  @override
  Future<PlatformPermission> permission() async {
    permissionReads++;
    return current;
  }

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    pageReads++;
    current = PlatformPermission.authorized;
    return [
      PlatformAsset(
        id: 'known-fixture',
        kind: LibraryKind.photo,
        title: 'known-fixture.jpg',
        modifiedAt: DateTime.utc(2026),
      ),
    ];
  }
}

void main() {
  test('full_access_after_initial_check_does_not_read_a_page', () async {
    final platform = _ChangingPermissionPlatform([
      PlatformPermission.limited,
      PlatformPermission.authorized,
      PlatformPermission.authorized,
    ]);
    final source = PhotoManagerLibrarySource(
      LimitedLibraryValidationPlatform(platform),
    );

    expect(await source.access(), LibraryAccess.limited);
    Object? failure;
    try {
      await source.assets().toList();
    } on Object catch (error) {
      failure = error;
    }

    expect(failure, isA<LibraryPlatformFailed>());
    expect(platform.permissionReads, 3);
    expect(platform.pageReads, 0);
    expect('$failure', 'LibraryPlatformFailed');
  });

  test('full_access_at_page_boundary_does_not_read_a_page', () async {
    final platform = _ChangingPermissionPlatform([
      PlatformPermission.limited,
      PlatformPermission.limited,
      PlatformPermission.authorized,
    ]);
    final source = PhotoManagerLibrarySource(
      LimitedLibraryValidationPlatform(platform),
    );

    expect(await source.access(), LibraryAccess.limited);
    Object? failure;
    try {
      await source.assets().toList();
    } on Object catch (error) {
      failure = error;
    }

    expect(failure, isA<LibraryPlatformFailed>());
    expect(platform.permissionReads, 3);
    expect(platform.pageReads, 0);
  });

  test('full_access_during_final_page_cannot_report_success', () async {
    final platform = _PermissionChangesDuringFinalPage();
    final expected = sha256.convert(utf8.encode('known-fixture')).toString();

    final result = await runLimitedLibraryValidation(platform, [expected]);

    expect(platform.pageReads, 1);
    expect(platform.permissionReads, 4);
    expect(result.count, 1);
    expect(result.fixtureSetMatches, isTrue);
    expect(result.state, 'full');
    expect(result.passed, isFalse);
  });
}
