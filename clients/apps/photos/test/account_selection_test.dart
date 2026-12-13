import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';

void main() {
  late Directory dir;
  late File file;
  late List<String> logged;
  late AccountSelection store;

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('stube-selection');
    file = File('${dir.path}/selection.json');
    logged = [];
    store = AccountSelection(file, log: logged.add);
  });
  tearDown(() => dir.delete(recursive: true));

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  test('a_missing_file_is_nothing_chosen_and_says_nothing', () async {
    expect(await store.load(), Selection.none);
    expect(logged, isEmpty);
    expect(file.existsSync(), isFalse, reason: 'reading never creates it');
  });

  test('select_writes_the_account_and_no_pending_server', () async {
    await store.select('key-1');

    expect(stored(), {'account': 'key-1', 'pendingServer': null});
    expect(store.current, const Selection(account: 'key-1'));
    expect(
      File('${file.path}.tmp').existsSync(),
      isFalse,
      reason: 'the temporary file is renamed over the real one',
    );
    expect(
      await AccountSelection(file, log: logged.add).load(),
      const Selection(account: 'key-1'),
    );
  });

  test('select_ends_a_pending_server', () async {
    file.writeAsStringSync(
      jsonEncode({
        'account': 'old',
        'pendingServer': 'https://new.example.org',
      }),
    );
    await store.load();

    await store.select('key-2');

    expect(stored(), {'account': 'key-2', 'pendingServer': null});
  });

  test('drop_pending_keeps_the_account', () async {
    file.writeAsStringSync(
      jsonEncode({
        'account': 'old',
        'pendingServer': 'https://new.example.org',
      }),
    );
    await store.load();

    await store.dropPending();

    expect(stored(), {'account': 'old', 'pendingServer': null});
  });

  test('an_invalid_file_reads_as_nothing_and_is_logged_once', () async {
    for (final body in [
      'not json',
      '[]',
      '{"account": 3}',
      '{"pendingServer": []}',
    ]) {
      file.writeAsStringSync(body);
      expect(await store.load(), Selection.none, reason: body);
    }
    expect(logged, ['selection_invalid'], reason: 'one code, once');
    expect(
      file.readAsStringSync(),
      '{"pendingServer": []}',
      reason: 'untouched',
    );
  });

  test('concurrent_writes_end_in_the_last_one_with_a_valid_file', () async {
    final writes = [for (var i = 0; i < 6; i++) store.select('key-$i')];
    await Future.wait(writes);

    expect(stored()['account'], 'key-5');
    expect(store.current.account, 'key-5');
  });

  test('a_failed_write_throws_and_leaves_the_last_selection', () async {
    await store.select('key-1');
    final broken = AccountSelection(
      File('${dir.path}/missing/selection.json'),
      log: logged.add,
    );

    await expectLater(
      broken.select('key-2'),
      throwsA(isA<FileSystemException>()),
    );

    expect(broken.current, Selection.none);
    expect(stored()['account'], 'key-1');
  });

  test('a_failed_write_does_not_stop_the_next_one', () async {
    final failing = AccountSelection(
      File('${dir.path}/missing/selection.json'),
      log: logged.add,
    );
    await expectLater(failing.select('a'), throwsA(isA<FileSystemException>()));
    await Directory('${dir.path}/missing').create();

    await failing.select('b');

    expect(failing.current.account, 'b');
  });

  test('an_unusable_selection_is_logged_once_per_code', () {
    store
      ..noteUnusable('selection_account_unknown')
      ..noteUnusable('selection_account_unknown')
      ..noteUnusable('selection_pending_unknown');

    expect(logged, ['selection_account_unknown', 'selection_pending_unknown']);
  });
}
