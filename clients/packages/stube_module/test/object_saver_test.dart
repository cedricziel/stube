import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_api/stube_api.dart' show StubeProblem;
import 'package:stube_module/stube_module.dart';

const _id = 'stube:files:file:0190aa00-0000-7000-8000-000000000003';
const _uuid = '0190aa00-0000-7000-8000-000000000003';

StubeProblem _problem(int status) => StubeProblem(
  type: 'urn:stube:problem:test',
  title: 'Refused',
  status: status,
);

class _Dialog implements SaveDialog {
  _Dialog(this.root);

  final Directory root;
  final saved = <({String name, String body, String path})>[];
  final scratches = <Directory>[];
  Future<bool> Function(String path)? onSave;
  bool answer = true;

  @override
  Future<Directory> createScratchDirectory() async {
    final directory = await root.createTemp('save-');
    scratches.add(directory);
    return directory;
  }

  @override
  Future<bool> save({required String sourcePath}) async {
    saved.add((
      name: File(sourcePath).uri.pathSegments.last,
      body: File(sourcePath).readAsStringSync(),
      path: sourcePath,
    ));
    return onSave == null ? answer : onSave!(sourcePath);
  }
}

void main() {
  late Directory root;
  late _Dialog dialog;
  late List<String> contentAsked;
  late List<List<String>> lookups;
  late List<ObjectRef> found;
  late Stream<List<int>> Function() content;
  late bool current;

  ObjectRef file({String type = 'files/file', String? title = 'notes.txt'}) =>
      ObjectRef(id: _id, type: type, title: title);

  ObjectSaver saver() => ObjectSaver(
    resolve: (ids) async {
      lookups.add(ids);
      return found;
    },
    openContent: (id) async {
      contentAsked.add(id);
      return content();
    },
    dialog: dialog,
    isCurrent: () => current,
  );

  void expectNoScratchLeft() {
    for (final directory in dialog.scratches) {
      expect(directory.existsSync(), isFalse, reason: directory.path);
    }
  }

  setUp(() {
    root = Directory.systemTemp.createTempSync('object-saver-test-');
    dialog = _Dialog(root);
    contentAsked = [];
    lookups = [];
    found = [file()];
    content = () => Stream.value(utf8.encode('Milk, eggs'));
    current = true;
  });

  tearDown(() => root.deleteSync(recursive: true));

  test('saves_the_file_the_person_chose', () async {
    final saved = await saver().save(_id);

    expect(saved, isTrue);
    expect(lookups, [
      [_id],
    ]);
    expect(contentAsked, [_uuid]);
    expect(dialog.saved.single.name, 'notes.txt');
    expect(dialog.saved.single.body, 'Milk, eggs');
    expectNoScratchLeft();
  });

  test('saves_an_address_book_file', () async {
    const book = 'stube:contacts:book:$_uuid';
    final asked = <String>[];
    ObjectSaver books({bool supported = true}) => ObjectSaver(
      resolve: (ids) async => [
        const ObjectRef(
          id: book,
          type: 'contacts/book',
          title: 'Private contacts',
        ),
      ],
      openContent: (id) => fail('a contacts file is not a file of Files'),
      openContacts: supported
          ? (id) async {
              asked.add(id);
              return Stream.value(utf8.encode('BEGIN:VCARD'));
            }
          : null,
      dialog: dialog,
      isCurrent: () => current,
    );

    expect(await books().save(book), isTrue);

    expect(asked, [_uuid]);
    expect(dialog.saved.single.name, 'Private contacts.vcf');
    expect(dialog.saved.single.body, 'BEGIN:VCARD');
    expectNoScratchLeft();
    await expectLater(
      books(supported: false).save(book),
      throwsA(isA<ObjectNotSavable>()),
    );
  });

  test('saves_a_calendar_file', () async {
    const id = 'stube:calendar:calendar:$_uuid';
    found = [
      const ObjectRef(
        id: id,
        type: 'calendar/calendar',
        title: 'Private calendar',
      ),
    ];
    await expectLater(saver().save(id), throwsA(isA<ObjectNotSavable>()));

    final saved = await ObjectSaver(
      resolve: (ids) async => found,
      openContent: (id) async => throw StateError('not a Files object'),
      openCalendar: (id) async {
        contentAsked.add(id);
        return Stream.value(utf8.encode('BEGIN:VCALENDAR'));
      },
      dialog: dialog,
      isCurrent: () => current,
    ).save(id);

    expect(saved, isTrue);
    expect(contentAsked, [_uuid]);
    expect(dialog.saved.single.name, 'Private calendar.ics');
    expect(dialog.saved.single.body, 'BEGIN:VCALENDAR');
    expectNoScratchLeft();
  });

  test('saves_an_added_calendar', () async {
    const id = 'stube:calendar:added:$_uuid';
    found = [
      const ObjectRef(id: id, type: 'calendar/added', title: 'Club: teams/1'),
    ];

    final saved = await ObjectSaver(
      resolve: (ids) async => found,
      openContent: (id) async => throw StateError('not a Files object'),
      openCalendar: (id) async {
        contentAsked.add(id);
        return Stream.value(utf8.encode('BEGIN:VCALENDAR'));
      },
      dialog: dialog,
      isCurrent: () => current,
    ).save(id);

    expect(saved, isTrue);
    expect(contentAsked, [_uuid]);
    // The slash names no directory.
    expect(dialog.saved.single.name, 'Club: teams_1.ics');
    expectNoScratchLeft();
  });

  test('saves_an_added_address_book', () async {
    const id = 'stube:contacts:added:$_uuid';
    found = [
      const ObjectRef(id: id, type: 'contacts/added', title: 'Club 1/2'),
    ];

    final saved = await ObjectSaver(
      resolve: (ids) async => found,
      openContent: (id) async => throw StateError('not a Files object'),
      openContacts: (id) async {
        contentAsked.add(id);
        return Stream.value(utf8.encode('BEGIN:VCARD'));
      },
      dialog: dialog,
      isCurrent: () => current,
    ).save(id);

    expect(saved, isTrue);
    expect(contentAsked, [_uuid]);
    expect(dialog.saved.single.name, 'Club 1_2.vcf');
    expect(dialog.saved.single.body, 'BEGIN:VCARD');
    expectNoScratchLeft();
  });

  test('cancel_saves_nothing_and_cleans_up', () async {
    dialog.answer = false;

    expect(await saver().save(_id), isFalse);

    expect(dialog.saved, hasLength(1));
    expectNoScratchLeft();
  });

  test('a_denied_object_opens_no_dialog', () async {
    found = [];

    await expectLater(saver().save(_id), throwsA(isA<ObjectNotFound>()));

    expect(contentAsked, isEmpty);
    expect(dialog.saved, isEmpty);
    expect(dialog.scratches, isEmpty);
  });

  test('another_object_in_the_answer_is_never_saved', () async {
    found = [
      const ObjectRef(
        id: 'stube:files:file:0190aa00-0000-7000-8000-000000000099',
        type: 'files/file',
        title: 'other.txt',
      ),
    ];

    await expectLater(saver().save(_id), throwsA(isA<ObjectNotFound>()));

    expect(contentAsked, isEmpty);
  });

  test('an_object_that_is_not_a_file_is_not_saved', () async {
    for (final type in ['files/folder', 'photos/asset']) {
      found = [file(type: type)];

      await expectLater(saver().save(_id), throwsA(isA<ObjectNotSavable>()));
    }

    expect(contentAsked, isEmpty);
    expect(dialog.saved, isEmpty);
  });

  test('a_lookup_the_server_rejects_as_invalid_is_not_found', () async {
    final rejecting = ObjectSaver(
      resolve: (ids) async => throw const StubeProblem(
        type: 'urn:stube:problem:validation',
        title: 'Invalid',
        status: 400,
      ),
      openContent: (id) async => content(),
      dialog: dialog,
      isCurrent: () => true,
    );

    await expectLater(rejecting.save(_id), throwsA(isA<ObjectNotFound>()));
  });

  test('a_forbidden_or_missing_content_request_opens_no_dialog', () async {
    for (final status in [403, 404]) {
      final refusing = ObjectSaver(
        resolve: (ids) async => found,
        openContent: (id) async => throw _problem(status),
        dialog: dialog,
        isCurrent: () => true,
      );

      await expectLater(
        refusing.save(_id),
        throwsA(isA<ObjectNotFound>()),
        reason: '$status',
      );
    }

    expect(dialog.saved, isEmpty);
    expectNoScratchLeft();
  });

  test('any_other_failure_passes_through_for_the_bridge_to_hide', () async {
    final failing = ObjectSaver(
      resolve: (ids) async => found,
      openContent: (id) async => throw _problem(500),
      dialog: dialog,
      isCurrent: () => true,
    );

    await expectLater(failing.save(_id), throwsA(isA<StubeProblem>()));

    expect(dialog.saved, isEmpty);
  });

  test('a_household_switch_during_the_download_opens_no_dialog', () async {
    final started = Completer<void>();
    final body = StreamController<List<int>>(onListen: started.complete);
    content = () => body.stream;

    final pending = saver().save(_id);
    await started.future;
    body.add(utf8.encode('Milk'));
    current = false;
    await body.close();

    await expectLater(pending, throwsA(isA<StateError>()));
    expect(dialog.saved, isEmpty);
    expectNoScratchLeft();
  });

  test('a_household_switch_during_the_lookup_asks_for_no_bytes', () async {
    final lookup = Completer<List<ObjectRef>>();
    final slow = ObjectSaver(
      resolve: (ids) => lookup.future,
      openContent: (id) async {
        contentAsked.add(id);
        return content();
      },
      dialog: dialog,
      isCurrent: () => current,
    );

    final pending = slow.save(_id);
    current = false;
    lookup.complete(found);

    await expectLater(pending, throwsA(isA<StateError>()));
    expect(contentAsked, isEmpty);
    expect(dialog.scratches, isEmpty);
  });

  test('a_save_asked_after_the_session_ended_sends_nothing', () async {
    current = false;

    await expectLater(saver().save(_id), throwsA(isA<StateError>()));

    expect(lookups, isEmpty);
    expect(contentAsked, isEmpty);
  });

  test('the_temporary_file_is_deleted_after_every_outcome', () async {
    // The dialog throws.
    dialog.onSave = (path) async => throw StateError('no activity');
    await expectLater(saver().save(_id), throwsA(isA<StateError>()));
    dialog.onSave = null;

    // The download breaks halfway.
    content = () async* {
      yield utf8.encode('Milk');
      throw const SocketException('reset');
    };
    await expectLater(saver().save(_id), throwsA(isA<SocketException>()));

    // The person saved, then cancelled.
    content = () => Stream.value(utf8.encode('Milk'));
    await saver().save(_id);
    dialog.answer = false;
    await saver().save(_id);

    expect(dialog.scratches, hasLength(4));
    expectNoScratchLeft();
    expect(root.listSync(), isEmpty);
  });

  test(
    'the_name_comes_from_the_lookup_and_cannot_leave_the_directory',
    () async {
      for (final (title, expected) in [
        ('../../etc/passwd', 'passwd'),
        (r'C:\Users\me\x.txt', 'x.txt'),
        ('a\u0000b\nc.txt', 'abc.txt'),
        ('  ', 'file'),
        (null, 'file'),
        ('..', 'file'),
      ]) {
        found = [file(title: title)];

        await saver().save(_id);

        expect(dialog.saved.last.name, expected, reason: '$title');
        expect(
          dialog.saved.last.path,
          equals(
            '${dialog.scratches.last.path}${Platform.pathSeparator}$expected',
          ),
          reason: '$title',
        );
      }
    },
  );
}
