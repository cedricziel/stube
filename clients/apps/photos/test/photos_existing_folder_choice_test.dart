// The choice between continuing an earlier device folder and setting this phone up as new
// (mobile-apps 17.2, the screen half). Discovery is injected: a held fake, and once the real
// finder over the Files fake. The screen binds, registers, writes and uploads nothing.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/photos_existing_folder_choice.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/fake_files_server.dart';

const _alex = AccountScope(server: 'https://home.example', account: 'alex');
const _bea = AccountScope(server: 'https://second.example', account: 'bea');
const _anna = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000001',
  name: "Anna's iPhone",
);
const _annaAgain = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000002',
  name: "Anna's iPhone",
);
const _pixel = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000003',
  name: 'Pixel 8',
);

Finder _continueOf(ExistingDeviceFolder folder) =>
    find.byKey(ValueKey('photos-existing-folder-continue-${folder.id}'));
final _new = find.byKey(const ValueKey('photos-existing-folder-new'));
final _retry = find.byKey(const ValueKey('photos-existing-folder-retry'));
final _skip = find.byKey(const ValueKey('photos-existing-folder-skip'));

void main() {
  late List<AccountScope> asked;
  late List<Completer<ExistingDeviceFolders>> replies;
  late List<ExistingFolderChoice> chosen;
  late int skipped;
  var scope = _alex;
  var session = Object();

  Future<ExistingDeviceFolders> held(AccountScope s) {
    asked.add(s);
    final reply = Completer<ExistingDeviceFolders>();
    replies.add(reply);
    return reply.future;
  }

  Widget screen([Future<ExistingDeviceFolders> Function(AccountScope)? find]) =>
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosExistingFolderChoice(
            scope: scope,
            session: session,
            find: find ?? held,
            onChosen: chosen.add,
            onSkip: () => skipped++,
          ),
        ),
      );

  void tall(WidgetTester tester) {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> open(WidgetTester tester, ExistingDeviceFolders first) async {
    tall(tester);
    await tester.pumpWidget(screen());
    replies.last.complete(first);
    await tester.pump();
  }

  setUp(() {
    asked = [];
    replies = [];
    chosen = [];
    skipped = 0;
    scope = _alex;
    session = Object();
  });

  testWidgets('existing_device_folder_offered', (tester) async {
    await open(tester, const DeviceFoldersFound([_anna]));

    expect(_continueOf(_anna), findsOneWidget);
    expect(find.text("Continue backup of Anna's iPhone"), findsOneWidget);
    expect(_new, findsOneWidget, reason: 'a new backup stays a choice');
    expect(asked, [_alex]);
  });

  group('nothing is chosen for the person', () {
    testWidgets('showing the folders chooses nothing', (tester) async {
      await open(tester, const DeviceFoldersFound([_anna, _pixel]));
      await tester.pump(const Duration(seconds: 5));

      expect(chosen, isEmpty);
      expect(skipped, 0);
    });

    testWidgets('a folder is continued by pressing its own button, once', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna, _pixel]));

      await tester.tap(_continueOf(_pixel));
      await tester.pump();
      await tester.tap(_continueOf(_pixel), warnIfMissed: false);
      await tester.tap(_new, warnIfMissed: false);
      await tester.pump();

      expect(chosen, hasLength(1));
      final choice = chosen.single as ContinueExistingFolder;
      expect(choice.folder.id, _pixel.id);
      expect(choice.folder.name, 'Pixel 8');
    });

    testWidgets('setting up as new is its own outcome, never a folder', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      await tester.tap(_new);
      await tester.pump();

      expect(chosen.single, isA<SetUpAsNew>());
      expect(skipped, 0);
    });

    testWidgets('skipping leaves without choosing', (tester) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      await tester.tap(_skip);
      await tester.pump();

      expect(skipped, 1);
      expect(chosen, isEmpty);
    });

    testWidgets('folders that cannot be continued are said, not offered', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna], withheld: 2));

      expect(find.textContaining('2 other folders'), findsOneWidget);
      expect(find.textContaining('shared'), findsOneWidget);
      expect(_continueOf(_anna), findsOneWidget);
    });
  });

  group('looking, finding nothing, not knowing', () {
    testWidgets('while it looks only skipping is possible', (tester) async {
      tall(tester);
      await tester.pumpWidget(screen());

      expect(find.byType(StubeLoading), findsOneWidget);
      expect(_new, findsNothing);
      expect(_skip, findsOneWidget);
    });

    testWidgets('a private home with no folder says so, and offers a new '
        'backup only', (tester) async {
      await open(tester, const DeviceFoldersFound([]));

      expect(find.textContaining('No earlier backup'), findsOneWidget);
      expect(_new, findsOneWidget);
      expect(find.textContaining('Continue backup of'), findsNothing);
      expect(find.byType(StubeMessageBlock), findsOneWidget);
      expect(find.textContaining('could not be checked'), findsNothing);
    });

    testWidgets('folders that were found but cannot be continued are not '
        '"none"', (tester) async {
      await open(tester, const DeviceFoldersFound([], withheld: 1));

      expect(find.textContaining('1 other folder'), findsOneWidget);
      expect(find.textContaining('No earlier backup'), findsNothing);
      expect(_new, findsOneWidget);
    });

    for (final (problem, words) in [
      (DeviceFoldersProblem.unavailable, 'couldn’t be reached'),
      (DeviceFoldersProblem.unverified, 'could not be checked'),
      (DeviceFoldersProblem.shared, 'is shared'),
      (DeviceFoldersProblem.sessionChanged, 'account changed'),
    ]) {
      testWidgets('$problem is not none: it says so and can be retried', (
        tester,
      ) async {
        await open(tester, DeviceFoldersUnknown(problem));

        expect(find.textContaining(words), findsOneWidget);
        expect(find.textContaining('No earlier backup'), findsNothing);
        expect(_retry, findsOneWidget);
        expect(_new, findsOneWidget, reason: 'a new name stays possible');
        expect(find.textContaining('Continue backup of'), findsNothing);
        expect(chosen, isEmpty);
      });
    }

    testWidgets('a retry looks again, shows nothing old meanwhile and then '
        'what it finds', (tester) async {
      await open(
        tester,
        const DeviceFoldersUnknown(DeviceFoldersProblem.unavailable),
      );

      await tester.tap(_retry);
      await tester.pump();
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(_retry, findsNothing);
      expect(asked, [_alex, _alex]);

      replies.last.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();
      expect(_continueOf(_anna), findsOneWidget);
    });

    testWidgets('a discovery that throws is unknown, not none', (tester) async {
      tall(tester);
      await tester.pumpWidget(screen((_) async => throw StateError('no')));
      await tester.pump();

      expect(find.textContaining('could not be checked'), findsOneWidget);
      expect(find.textContaining('No earlier backup'), findsNothing);
    });
  });

  group('the words are about candidates, not proven backups', () {
    testWidgets('the offer says what the folders are, not what they hold', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      expect(find.textContaining('could be earlier backups'), findsOneWidget);
      expect(find.textContaining('already holds backups'), findsNothing);
      expect(find.textContaining('other phones'), findsNothing);
    });

    testWidgets('none is said of folders', (tester) async {
      await open(tester, const DeviceFoldersFound([]));

      expect(find.textContaining('No earlier backup folder'), findsOneWidget);
    });
  });

  group('a folder that changed while it was checked', () {
    testWidgets('is said and can be looked for again, or a new backup made', (
      tester,
    ) async {
      await open(
        tester,
        const DeviceFoldersUnknown(DeviceFoldersProblem.changed),
      );

      expect(find.textContaining('changed while'), findsOneWidget);
      expect(find.textContaining('No earlier backup'), findsNothing);
      expect(_retry, findsOneWidget);
      expect(_new, findsOneWidget);
      expect(find.textContaining('Continue backup of'), findsNothing);

      await tester.tap(_retry);
      await tester.pump();
      expect(asked, hasLength(2));
    });
  });

  group('the session behind the screen', () {
    testWidgets('an ordinary rebuild keeps the folders and looks no more', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      await tester.pumpWidget(screen());
      await tester.pumpWidget(screen());
      await tester.pump();

      expect(asked, [_alex]);
      expect(_continueOf(_anna), findsOneWidget);
      expect(find.byType(StubeLoading), findsNothing);
    });

    testWidgets('a new session of the same account starts over at once', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      session =
          Object(); // the same scope, signed in again or another household
      await tester.pumpWidget(screen());

      expect(_continueOf(_anna), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(asked, [_alex, _alex]);
    });

    testWidgets('a delayed answer of the replaced session is dropped', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(screen());
      session = Object();
      await tester.pumpWidget(screen());

      replies.first.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();
      expect(_continueOf(_anna), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);

      replies.last.complete(const DeviceFoldersFound([_pixel]));
      await tester.pump();
      expect(_continueOf(_pixel), findsOneWidget);
      expect(_continueOf(_anna), findsNothing);
    });

    testWidgets('an already shown choice cannot be pressed through a callback '
        'captured before the replacement', (tester) async {
      await open(tester, const DeviceFoldersFound([_anna]));
      final staleContinue = tester
          .widget<OutlinedButton>(_continueOf(_anna))
          .onPressed!;
      final staleNew = tester.widget<FilledButton>(_new).onPressed!;
      final staleSkip = tester.widget<TextButton>(_skip).onPressed!;

      session = Object();
      await tester.pumpWidget(screen());
      staleContinue();
      staleNew();
      staleSkip();
      await tester.pump();

      expect(chosen, isEmpty);
      expect(skipped, 0);

      // The new session's own answer works, and the old callbacks still do not.
      replies.last.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();
      staleContinue();
      expect(chosen, isEmpty);
      await tester.tap(_continueOf(_anna));
      expect(chosen, hasLength(1));
    });

    testWidgets('a callback captured before a retry is stale too', (
      tester,
    ) async {
      await open(tester, const DeviceFoldersFound([_anna]));
      final stale = tester
          .widget<OutlinedButton>(_continueOf(_anna))
          .onPressed!;
      // The folders are gone with a new look; a retry exists only in unknown, so an account
      // change stands for it here.
      scope = _bea;
      await tester.pumpWidget(screen());
      stale();

      expect(chosen, isEmpty);
    });
  });

  group('a folder is its id, not its name', () {
    testWidgets('a same-named folder found on the next look is the one '
        'continued', (tester) async {
      await open(
        tester,
        const DeviceFoldersUnknown(DeviceFoldersProblem.unavailable),
      );
      await tester.tap(_retry);
      await tester.pump();
      replies.last.complete(const DeviceFoldersFound([_annaAgain]));
      await tester.pump();

      expect(_continueOf(_anna), findsNothing);
      await tester.tap(_continueOf(_annaAgain));
      await tester.pump();

      final choice = chosen.single as ContinueExistingFolder;
      expect(choice.folder.id, _annaAgain.id);
      expect(choice.folder.id, isNot(_anna.id));
    });

    testWidgets('after an account change the old folders are gone at once and '
        'a late answer of the old account is dropped', (tester) async {
      await open(tester, const DeviceFoldersFound([_anna]));

      scope = _bea;
      await tester.pumpWidget(screen());
      await tester.pump();

      expect(_continueOf(_anna), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
      expect(asked, [_alex, _bea]);

      replies.last.complete(const DeviceFoldersFound([_annaAgain]));
      await tester.pump();
      expect(_continueOf(_annaAgain), findsOneWidget);
      await tester.tap(_continueOf(_annaAgain));
      expect(
        (chosen.single as ContinueExistingFolder).folder.id,
        _annaAgain.id,
      );
    });
  });

  group('late answers', () {
    testWidgets('an answer of the previous account is dropped', (tester) async {
      tall(tester);
      await tester.pumpWidget(screen());
      scope = _bea;
      await tester.pumpWidget(screen());

      replies.first.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();

      expect(_continueOf(_anna), findsNothing);
      expect(find.byType(StubeLoading), findsOneWidget);
    });

    testWidgets('the answer of a retry is the one shown', (tester) async {
      await open(
        tester,
        const DeviceFoldersUnknown(DeviceFoldersProblem.unavailable),
      );
      await tester.tap(_retry);
      await tester.pump();
      replies.last.complete(const DeviceFoldersFound([_pixel]));
      await tester.pump();

      expect(_continueOf(_pixel), findsOneWidget);
    });

    testWidgets('an answer after skipping changes and chooses nothing', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(screen());
      await tester.tap(_skip);
      await tester.pump();

      replies.single.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();

      expect(skipped, 1);
      expect(chosen, isEmpty);
      expect(_continueOf(_anna), findsNothing);
    });

    testWidgets('an answer after the screen is gone does nothing', (
      tester,
    ) async {
      tall(tester);
      await tester.pumpWidget(screen());
      await tester.pumpWidget(const SizedBox());

      replies.single.complete(const DeviceFoldersFound([_anna]));
      await tester.pump();

      expect(tester.takeException(), isNull);
      expect(chosen, isEmpty);
    });

    testWidgets('after a choice, a second one is not possible', (tester) async {
      await open(tester, const DeviceFoldersFound([_anna]));
      await tester.tap(_new);
      await tester.pump();
      await tester.tap(_skip, warnIfMissed: false);
      await tester.tap(_continueOf(_anna), warnIfMissed: false);
      await tester.pump();

      expect(chosen, hasLength(1));
      expect(skipped, 0);
    });
  });

  group('with the real discovery over the Files fake', () {
    late FakeFilesServer server;

    Future<ExistingDeviceFolders> discover(AccountScope _) {
      final session = StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: server.client,
      );
      return ExistingDeviceFolderFinder(
        files: FilesBackupClient(session),
        sharing: SharingClient(session),
        isCurrent: () => true,
      ).find();
    }

    setUp(() {
      server = FakeFilesServer();
      final photos = server.addFolder('Photos', parent: server.root.id);
      server.addFolder("Anna's iPhone", parent: photos.id);
    });

    Future<void> shown(WidgetTester tester) async {
      tall(tester);
      await tester.pumpWidget(screen(discover));
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 200)),
      );
      await tester.pump();
    }

    for (final (label, key) in [
      ('setting up as new', _new),
      ('skipping', _skip),
    ]) {
      testWidgets('$label binds, creates and uploads nothing', (tester) async {
        final before = server.nodes.length;
        await shown(tester);
        expect(find.textContaining('Continue backup of'), findsOneWidget);

        await tester.tap(key);
        await tester.pump();

        expect(server.seen.map((r) => r.method).toSet(), {'GET'});
        expect(server.nodes.length, before);
        expect(chosen.length + skipped, 1);
      });
    }

    testWidgets('continuing is a choice only: the id of the folder Files '
        'holds, and nothing is written', (tester) async {
      final before = server.nodes.length;
      await shown(tester);
      final folder = server.folderAt("Photos/Anna's iPhone")!;

      await tester.tap(
        _continueOf(ExistingDeviceFolder(id: folder.id, name: folder.name)),
      );
      await tester.pump();

      expect((chosen.single as ContinueExistingFolder).folder.id, folder.id);
      expect(server.seen.map((r) => r.method).toSet(), {'GET'});
      expect(server.nodes.length, before);
    });
  });

  testWidgets('a small screen at a large text size keeps every action '
      'reachable', (tester) async {
    tester.view.physicalSize = const Size(320, 480);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MediaQuery(
        data: const MediaQueryData(
          size: Size(320, 480),
          textScaler: TextScaler.linear(2),
        ),
        child: screen(),
      ),
    );
    replies.single.complete(
      const DeviceFoldersFound([_anna, _pixel], withheld: 1),
    );
    await tester.pump();

    expect(tester.takeException(), isNull);
    final area = tester.getRect(find.byType(Scaffold));
    await tester.scrollUntilVisible(
      _continueOf(_pixel),
      100,
      scrollable: find.byType(Scrollable).first,
    );
    expect(find.text('Continue backup of Pixel 8'), findsOneWidget);
    for (final button in [_new, _skip]) {
      await tester.ensureVisible(button);
      await tester.pump();
      expect(area.contains(tester.getCenter(button)), isTrue);
    }
  });
}
