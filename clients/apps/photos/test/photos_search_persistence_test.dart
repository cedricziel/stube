// Search keeps nothing on the phone (photos-online-search group 7, task 7.3): a query, its
// results, a thumbnail and a failed search leave no file, no secret and no persistence API behind.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:stube_ui/stube_ui.dart';

import 'support/search_rig.dart';
import 'support/search_session.dart';

void main() {
  late SignedInSearch app;

  setUp(() async => app = await SignedInSearch.create());
  tearDown(() => app.dispose());

  /// Every file the app has in its private folder, with contents, bar the lock files that churn
  /// whenever any request is made.
  Map<String, String> saved() => {
    for (final entry in app.phone.files().entries)
      if (!entry.key.contains('/locks/')) entry.key: entry.value,
  };

  bool librarySaved() {
    final names = saved().keys.map((p) => p.split('/').last);
    return names.contains('index.json') &&
        !names.any((n) => n.endsWith('.part'));
  }

  testWidgets('photos_search_writes_nothing_durable', (tester) async {
    await app.open(tester);
    // The Library saves its own index as it opens. Search starts from there.
    for (var i = 0; i < 50 && !librarySaved(); i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
    }
    expect(librarySaved(), isTrue);
    final files = saved();
    final secrets = Map.of(app.phone.secrets.values);
    final folders = app.phone.support
        .listSync(recursive: true)
        .map((e) => e.path)
        .where((p) => !p.contains('/locks/'))
        .toSet();

    app.net.searchAnswer = (request) async =>
        request.url.queryParameters['cursor'] == null
        ? searchPage(0, 90, next: 'sealed-1')
        : searchPage(90, 95);
    await app.openSearch(tester);
    await app.search(tester, 'private query');
    expect(find.byType(StubeMediaGrid), findsOneWidget);
    await tester.drag(find.byType(StubeMediaGrid), const Offset(0, -4000));
    await app.frames(tester);
    expect(
      app.net.searches.length,
      greaterThan(1),
      reason: 'a second page was read',
    );

    // A refused search and a foreground return too.
    app.net.searchAnswer = (_) async => http.Response('', 503);
    await app.search(tester, 'another private query');
    await app.foreground(tester);
    await app.back(tester);

    expect(
      saved(),
      files,
      reason: 'no query, result or image was written to a file',
    );
    expect(
      app.phone.secrets.values,
      secrets,
      reason: 'and no secret was written',
    );
    expect(
      app.phone.support
          .listSync(recursive: true)
          .map((e) => e.path)
          .where((p) => !p.contains('/locks/'))
          .toSet(),
      folders,
      reason: 'no file or folder was created',
    );
    expect(saved().values.any((c) => c.contains('private query')), isFalse);
  });

  testWidgets(
    'the_write_check_notices_a_file_or_a_secret_that_search_would_have_written',
    (tester) async {
      await app.open(tester);
      final files = saved();
      final secrets = Map.of(app.phone.secrets.values);
      File('${app.phone.root.path}/last-query.txt').writeAsStringSync('x');
      expect(saved(), isNot(files));
      await app.phone.secrets.write('search-query', 'x');
      expect(app.phone.secrets.values, isNot(secrets));
    },
  );

  test('photos_search_uses_no_persistence_api', () {
    // The source of everything Search is made of reaches no file, preference, database or
    // keystore, so there is nothing for a query, a result or an image to be written to.
    final files = [
      for (final root in ['lib', '../../packages/stube_photos/lib/src'])
        for (final f in Directory(root).listSync())
          if (f is File && RegExp(r'photos_search_.*\.dart$').hasMatch(f.path))
            f,
      File(
        '../../packages/stube_photos/lib/src/photos_library_thumbnail_loader.dart',
      ),
    ];
    expect(files.length, greaterThan(6));
    const forbidden = [
      'dart:io',
      'shared_preferences',
      'path_provider',
      'sqflite',
      'package:drift',
      'package:hive',
      'flutter_secure_storage',
      'SecretStore',
      'File(',
      'Directory(',
      'writeAsString',
      'writeAsBytes',
    ];
    for (final file in files) {
      final code = file
          .readAsLinesSync()
          .where((l) => !l.trimLeft().startsWith('//'))
          .join('\n');
      for (final word in forbidden) {
        expect(code.contains(word), isFalse, reason: '${file.path} uses $word');
      }
    }
  });
}
