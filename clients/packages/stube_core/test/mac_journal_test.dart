import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  late Directory temp;
  final data = Uint8List.fromList(utf8.encode('Train'));
  const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
  final file = FilesNode.parse({
    'id': folder.replaceFirst('folder', 'file'),
    'name': 'Trip.txt',
    'kind': 'file',
    'origin': 'managed',
    'parent': folder,
    'content_version': 2,
    'blake3': digest(data),
    'size': 5,
  }, 'test');
  setUp(() => temp = Directory.systemTemp.createTempSync());
  tearDown(() => temp.deleteSync(recursive: true));
  MacJournal reopen([String scope = 'home']) =>
      MacJournal.open(temp, scope, folder, 'Stube-Test', '1:2');
  void save() {
    final journal = reopen();
    journal.record(file, true);
    journal.save();
  }

  test('legacy_difference_has_no_baseline', () {
    final journal = reopen();
    journal.record(file, false);
    journal.save();
    expect(reopen().entries, isEmpty);
    expect(reopen().review, 1);
  });
  test('verified_install_survives_restart', () {
    save();
    final saved = reopen();
    expect(saved.entries.single.id, file.id);
    expect(saved.entries.single.version, 2);
    expect(saved.entries.single.hash, digest(data));
    expect(saved.checked, isNotNull);
  });
  test('other_household_cannot_read_journal', () {
    save();
    expect(reopen('other').entries, isEmpty);
  });
  test('offline_reopen_shows_pending', () async {
    save();
    final status = await reopen().inspect(
      (_) async => Uint8List.fromList([42]),
    );
    expect(status.pending, 1);
    expect(status.review, 0);
  });
  test(
    'interrupted_pass_keeps_verified_document_without_advancing_time',
    () async {
      reopen().record(file, true);
      final partial = reopen();
      expect(partial.checked, isNull);
      final status = await partial.inspect(
        (_) async => Uint8List.fromList([42]),
      );
      expect(status.pending, 1);
      save();
      final timestamp = reopen().checked;
      reopen().record(file, true);
      expect(reopen().checked, timestamp);
    },
  );
  test('reappearing_remote_clears_review_before_interruption', () async {
    save();
    reopen().save();
    expect(reopen().review, 1);
    reopen().record(file, true);
    final result = await reopen().inspect(
      (_) async => Uint8List.fromList([42]),
    );
    expect(result.pending, 1);
    expect(result.review, 0);
  });
  test('absent_remote_needs_review', () async {
    save();
    reopen().save();
    expect(reopen().review, 1);
  });
  test('linked_draft_is_excluded', () async {
    save();
    final status = await reopen().inspect((_) async => null);
    expect(status.pending, 0);
    expect(status.review, 1);
  });
}
