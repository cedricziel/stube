// What Android may hand to Hub when another app shares a PDF (mobile-apps task 26.2c), as text:
// there is no Android SDK to build with, so the manifest and the Kotlin are checked the way the
// link intake's are (open_link_app_links_test.dart).

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

String _read(String path) => File(path).readAsStringSync();

String _withoutComments(String source) => source
    .replaceAll(RegExp(r'/\*[\s\S]*?\*/'), '')
    .replaceAll(RegExp(r'<!--[\s\S]*?-->'), '')
    .replaceAll(RegExp(r'//[^\n]*'), '');

void main() {
  final manifest = _read('android/app/src/main/AndroidManifest.xml');
  final xml = _withoutComments(manifest);
  final main = RegExp(
    r'<activity\s+android:name="\.MainActivity"[\s\S]*?</activity>',
  ).firstMatch(xml)!.group(0)!;
  final alias = RegExp(r'<activity-alias[\s\S]*?</activity-alias>')
      .allMatches(xml)
      .toList();
  final kotlin = _withoutComments(
    _read('android/app/src/main/kotlin/dev/stube/general/SharedFiles.kt'),
  );
  final activity = _read(
    'android/app/src/main/kotlin/dev/stube/general/MainActivity.kt',
  );

  test('android_offers_hub_for_one_or_more_pdfs', () {
    expect(alias, hasLength(1), reason: 'one alias, for the file share');
    final tag = alias.single.group(0)!;
    expect(tag, contains('android:exported="true"'));
    expect(
      RegExp('android.intent.category.DEFAULT').allMatches(tag),
      hasLength(2),
    );
    expect(tag, contains('android:enabled="true"'));
    expect(tag, contains('android:targetActivity=".MainActivity"'));
    final actions = RegExp(r'android:name="android\.intent\.action\.([A-Z_]+)"')
        .allMatches(tag)
        .map((m) => m[1])
        .toList();
    expect(actions, ['SEND', 'SEND_MULTIPLE']);
    final types = RegExp(r'android:mimeType="([^"]+)"')
        .allMatches(tag)
        .map((m) => m[1])
        .toList();
    expect(types, ['application/pdf', 'application/pdf']);
    expect(tag, isNot(contains('android:scheme')));
    expect(tag, isNot(contains('BROWSABLE')));
    expect(tag, isNot(contains('android:pathPrefix')));
  });

  test('main_activity_still_takes_text_shares_only', () {
    final types = RegExp(r'android:mimeType="([^"]+)"')
        .allMatches(main)
        .map((m) => m[1])
        .toList();
    expect(types, ['text/plain']);
    expect(main, isNot(contains('SEND_MULTIPLE')));
    expect(main, isNot(contains('application/pdf')));
  });

  test('no_storage_permission_is_requested', () {
    final permissions = RegExp(r'<uses-permission[^>]*android:name="([^"]+)"')
        .allMatches(xml)
        .map((m) => m[1])
        .toList();
    expect(permissions, ['android.permission.INTERNET']);
    expect(manifest, isNot(contains('READ_EXTERNAL_STORAGE')));
    expect(manifest, isNot(contains('READ_MEDIA')));
    expect(manifest, isNot(contains('requestLegacyExternalStorage')));
    expect(manifest, isNot(contains('<provider')));
  });

  group('the intake', () {
    test('takes_only_a_pdf_share_with_content_streams_of_other_apps', () {
      expect(kotlin, contains('Intent.ACTION_SEND_MULTIPLE'));
      expect(kotlin, contains('const val PDF = "application/pdf"'));
      expect(kotlin, contains('intent.type?.lowercase() != PDF'));
      expect(kotlin, contains('ContentResolver.SCHEME_CONTENT'));
      expect(kotlin, contains('context.packageName'));
      expect(kotlin, contains('MAX_FILES = 20'));
      expect(kotlin, isNot(contains('SCHEME_FILE')));
      expect(kotlin, isNot(contains('"file"')));
      expect(
        kotlin,
        isNot(contains('.path')),
        reason: 'no path is read from an address',
      );
    });

    test('provider_metadata_is_read_off_the_ui_thread', () {
      final describe = kotlin
          .split('"describe" ->')
          .last
          .split('"stage" ->')
          .first;
      expect(describe, contains('worker.execute'));
      expect(describe, contains('main.post'));
      expect(describe, contains('pending?.generation'));
      expect(kotlin, contains('filterIsInstance<Uri>()'));
    });

    test('reads_nothing_until_a_file_is_asked_for_by_index', () {
      final stage = kotlin.indexOf('private fun stage(');
      expect(stage, greaterThan(0));
      expect(
        kotlin.indexOf('openInputStream'),
        greaterThan(stage),
        reason: 'a stream is opened only when staging',
      );
      expect(RegExp('openInputStream').allMatches(kotlin), hasLength(1));
      for (final name in ['openFileDescriptor', 'openAssetFileDescriptor']) {
        expect(kotlin, isNot(contains(name)));
      }
    });

    test('copies_only_into_the_private_cache_with_names_it_makes', () {
      expect(kotlin, contains('File(context.cacheDir, STAGING)'));
      expect(kotlin, contains(r'File(staging, "$generation-$index")'));
      for (final outside in [
        'externalCacheDir',
        'getExternalFilesDir',
        'Environment.',
        'filesDir',
      ]) {
        expect(kotlin, isNot(contains(outside)), reason: outside);
      }
      expect(kotlin, contains('deleteCopies()'));
      expect(
        RegExp(r'deleteCopies\(\)').allMatches(kotlin).length,
        greaterThanOrEqualTo(4),
        reason: 'on start, on a newer share, on discard and on a failure path',
      );
    });

    test('never_launches_logs_or_keeps_a_grant', () {
      for (final forbidden in [
        'startActivity',
        'Log.',
        'println',
        'Timber',
        'takePersistableUriPermission',
        'grantUriPermission',
        'FLAG_GRANT',
        'SharedPreferences',
      ]) {
        expect(kotlin, isNot(contains(forbidden)), reason: forbidden);
      }
    });

    test('the_name_it_shows_cannot_carry_a_path_or_control_characters', () {
      expect(kotlin, contains(".substringAfterLast('/')"));
      expect(kotlin, contains(r".substringAfterLast('\\')"));
      expect(kotlin, contains('it.code >= 0x20'));
      expect(kotlin, contains('.take(MAX_NAME)'));
    });

    test('shares_the_channel_and_the_limit_with_dart', () {
      final dart = _read('lib/sharing/shared_files.dart');
      expect(kotlin, contains('"dev.stube.general/shared_files"'));
      expect(dart, contains("'dev.stube.general/shared_files'"));
      expect(dart, contains('count > 20'));
    });

    test('main_activity_offers_it_before_the_engine_can_route_it', () {
      expect(activity, contains('SharedFiles(applicationContext'));
      final offer = activity.indexOf(
        'sharedFiles?.offer(intent, notify = true)',
      );
      final route = activity.indexOf('super.onNewIntent(intent)');
      expect(offer, greaterThan(0));
      expect(offer, lessThan(route));
      expect(
        activity,
        contains('if (launchedNow) files.offer(intent, notify = false)'),
      );
    });
  });
}
