import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/module_web_view.dart';

const _household = 'stube:core:household:0190c1c2-0000-7000-8000-000000000002';
const _other = 'stube:core:household:0190c1c2-0000-7000-8000-000000000003';

TaskProgress _bytes(
  int done,
  int? total, [
  String label = 'Uploading 1 file',
]) => TaskProgress(label: label, done: done, total: total);

void main() {
  late ModuleProgressStore store;
  late int notified;

  ModuleProgressSink source(String module) =>
      store.openSource(moduleId: module, householdId: _household);

  setUp(() {
    store = ModuleProgressStore(householdId: _household);
    notified = 0;
    store.addListener(() => notified++);
  });

  tearDown(() => store.dispose());

  test('store_keeps_one_row_per_module_and_task', () {
    final files = source('files');
    final photos = source('photos');

    files.report('upload', _bytes(10, 100));
    photos.report('upload', _bytes(1, 5, 'Backing up'));
    files.report('upload', _bytes(40, 100));
    files.report('index', _bytes(0, null, 'Indexing'));

    expect(
      [
        for (final e in store.entries)
          '${e.moduleId}/${e.taskId} ${e.label} ${e.done}/${e.total}',
      ],
      [
        'files/upload Uploading 1 file 40/100',
        'photos/upload Backing up 1/5',
        'files/index Indexing 0/null',
      ],
    );
    expect(() => store.entries.clear(), throwsUnsupportedError);
  });

  test('store_drops_null_and_completed_tasks', () {
    final files = source('files');
    files.report('upload', _bytes(10, 100));
    files.report('scan', _bytes(2, null, 'Scanning'));
    files.report('empty', _bytes(0, 0, 'Nothing to send'));

    files.report('upload', _bytes(100, 100));
    files.report('scan', null);

    // A task of unknown or zero size is never complete, so it stays until null.
    expect(store.entries.map((e) => e.taskId), ['empty']);
    files.report('upload', null);
    files.report('never-started', null);
    files.report('upload', _bytes(5, 100));
    expect(store.entries.map((e) => e.taskId), ['empty', 'upload']);
  });

  test('a_row_is_told_about_only_when_it_changes', () {
    final files = source('files');
    files.report('upload', _bytes(10, 100));
    expect(notified, 1);
    files.report('upload', _bytes(10, 100));
    files.report('other', null);
    expect(notified, 1);
    files.report('upload', _bytes(11, 100));
    files.report('upload', null);
    expect(notified, 3);
  });

  test('store_refuses_another_household', () {
    expect(
      () => store.openSource(moduleId: 'files', householdId: _other),
      throwsArgumentError,
    );
    expect(store.entries, isEmpty);
  });

  test('a_closed_source_shows_nothing_late', () {
    final old = source('files');
    old.report('upload', _bytes(1, 4));
    old.close();
    expect(store.entries, isEmpty);

    old.report('upload', _bytes(2, 4));
    expect(store.entries, isEmpty);

    // A source that was only cleared goes on reporting for its next page.
    final next = source('files');
    next.report('upload', _bytes(1, 4));
    next.clear();
    expect(store.entries, isEmpty);
    next.report('upload', _bytes(2, 4));
    expect(store.entries, hasLength(1));
  });

  test('an_old_page_does_not_end_the_row_of_a_new_one', () {
    final old = source('files');
    final fresh = source('files');
    old.report('upload', _bytes(1, 4, 'Old'));
    fresh.report('upload', _bytes(2, 4, 'New'));

    old.report('upload', _bytes(3, 4, 'Old'));
    old.report('upload', null);
    expect(store.entries.map((e) => e.label), ['New']);
    old.report('upload', _bytes(4, 4, 'Old'));
    expect(store.entries.map((e) => e.label), ['New']);
    old.clear();
    expect(notified, 2);

    expect(store.entries.map((e) => e.label), ['New']);
  });

  test('disposing_the_store_ends_every_row_and_refuses_reports', () {
    final files = source('files');
    files.report('upload', _bytes(1, 4));
    store.dispose();

    expect(store.entries, isEmpty);
    files.report('upload', _bytes(2, 4));
    expect(store.entries, isEmpty);
    expect(
      () => store.openSource(moduleId: 'files', householdId: _household),
      throwsStateError,
    );
  });
}
