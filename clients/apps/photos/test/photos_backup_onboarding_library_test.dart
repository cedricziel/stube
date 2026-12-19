// The real access, settings and count behind the onboarding ports (mobile-apps 17.1), over a
// synthetic library: no platform, no prompt, no photo bytes. Every answer that matters is held
// until the test releases it, so a session change, a revocation or a failure lands exactly
// where the test says.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_ui/stube_ui.dart';

const _alex = AccountScope(server: 'https://home.example', account: 'alex');
const _bea = AccountScope(server: 'https://second.example', account: 'bea');

/// A library the test holds: access can be gated, the enumeration can wait before an asset,
/// and every call is counted. Nothing here reads content.
final class _Library implements LibrarySource {
  _Library(this.items);

  List<LibraryAsset> items;
  LibraryAccess level = LibraryAccess.full;
  Completer<void>? accessGate;
  Completer<void>? enumerationGate;
  int gateBefore = 0;
  Object? failure;
  int failAfter = 0;
  int accessReads = 0;
  int enumerations = 0;
  int active = 0;
  int mostActive = 0;
  int yielded = 0;
  int opens = 0;

  @override
  Future<LibraryAccess> access() async {
    accessReads++;
    final gate = accessGate;
    if (gate != null) await gate.future;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    active++;
    if (active > mostActive) mostActive = active;
    try {
      for (var i = 0; i < items.length; i++) {
        if (failure != null && i >= failAfter) throw failure!;
        final gate = enumerationGate;
        if (gate != null && i == gateBefore) await gate.future;
        yield items[i];
        yielded++;
      }
    } finally {
      active--;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opens++;
    return const Stream.empty();
  }
}

final class _Requester implements BackupAccessRequester {
  _Requester(this.onRequest);
  final void Function() onRequest;
  int requests = 0;
  Completer<void>? gate;

  @override
  Future<void> request() async {
    requests++;
    final held = gate;
    if (held != null) await held.future;
    onRequest();
  }
}

final class _Location implements MediaLocationReader {
  bool held = true;
  int reads = 0;

  @override
  Future<bool> granted() async {
    reads++;
    return held;
  }
}

final class _Settings implements AppSettingsOpener {
  int opened = 0;
  Completer<void>? gate;
  Object? failure;

  @override
  Future<void> open() async {
    opened++;
    final held = gate;
    if (held != null) await held.future;
    if (failure case final f?) throw f;
  }
}

LibraryAsset _photo(String id, DateTime? takenAt, {DateTime? modifiedAt}) =>
    LibraryAsset(
      localId: id,
      kind: LibraryKind.photo,
      originalName: '$id.jpg',
      modifiedAt: modifiedAt ?? DateTime.utc(2026, 1, 1),
      takenAt: takenAt,
    );

LibraryAsset _video(String id, DateTime? takenAt) => LibraryAsset(
  localId: id,
  kind: LibraryKind.video,
  originalName: '$id.mp4',
  modifiedAt: DateTime.utc(2026, 1, 1),
  takenAt: takenAt,
);

BackupSetupCountRequest _ask(
  AccountScope scope, {
  DateTime? since,
  bool videos = true,
}) =>
    BackupSetupCountRequest(scope: scope, since: since, includeVideos: videos);

void main() {
  late _Library library;
  late _Location location;
  late _Requester requester;
  late _Settings settings;
  late AccountScope? signedIn;
  late PhotosBackupOnboardingLibrary adapter;
  final day = DateTime.utc(2026, 12, 19);

  setUp(() {
    library = _Library([
      _photo('a', day.add(const Duration(hours: 12))),
      _video('b', day.add(const Duration(hours: 1))),
      _photo('c', day.subtract(const Duration(seconds: 1))),
      _video('d', day.subtract(const Duration(days: 3))),
      _photo('e', null, modifiedAt: day.subtract(const Duration(days: 9))),
    ]);
    location = _Location();
    requester = _Requester(() {});
    settings = _Settings();
    signedIn = _alex;
    adapter = PhotosBackupOnboardingLibrary(
      access: BackupAccessFlow(
        source: library,
        location: location,
        requester: requester,
      ),
      source: library,
      settings: settings,
      currentScope: () => signedIn,
    );
  });

  group('reading access', () {
    test('looks at the permission only: no prompt, no scan', () async {
      final access = await adapter.readAccess(_alex);

      expect(access.media, LibraryAccess.full);
      expect(access.location, isTrue);
      expect(requester.requests, 0);
      expect(library.enumerations, 0);
      expect(library.opens, 0);
    });

    test('says what was revoked, the next time it is read', () async {
      expect((await adapter.readAccess(_alex)).media, LibraryAccess.full);
      library.level = LibraryAccess.denied;

      expect((await adapter.readAccess(_alex)).media, LibraryAccess.denied);
    });

    test(
      'reports a partial grant and a missing location as they are',
      () async {
        library.level = LibraryAccess.limited;
        location.held = false;

        final access = await adapter.readAccess(_alex);

        expect(access.selectedOnly, isTrue);
        expect(access.location, isFalse);
      },
    );

    test('is not answered for an account that is not signed in', () async {
      await expectLater(
        adapter.readAccess(_bea),
        throwsA(isA<OnboardingSessionChanged>()),
      );
      expect(library.accessReads, 0, reason: 'nothing was asked of the phone');
    });

    test('a read answered after the session changed is refused', () async {
      library.accessGate = Completer<void>();
      final read = adapter.readAccess(_alex);
      final result = expectLater(
        read,
        throwsA(isA<OnboardingSessionChanged>()),
      );

      signedIn = _bea;
      library.accessGate!.complete();

      await result;
    });

    test('a platform failure names only its type', () async {
      final failing = _FailingAccess();
      final broken = PhotosBackupOnboardingLibrary(
        access: BackupAccessFlow(
          source: failing,
          location: location,
          requester: requester,
        ),
        source: failing,
        settings: settings,
        currentScope: () => _alex,
      );

      await expectLater(
        broken.readAccess(_alex),
        throwsA(
          isA<LibraryPlatformFailed>().having(
            (e) => e.causeType,
            'causeType',
            'StateError',
          ),
        ),
      );
    });
  });

  group('requesting access', () {
    setUp(() {
      library.level = LibraryAccess.notDetermined;
      location.held = false;
      requester = _Requester(() {
        library.level = LibraryAccess.limited;
        location.held = true;
      });
      adapter = PhotosBackupOnboardingLibrary(
        access: BackupAccessFlow(
          source: library,
          location: location,
          requester: requester,
        ),
        source: library,
        settings: settings,
        currentScope: () => signedIn,
      );
    });

    test('raises the prompts once and reports what was granted', () async {
      final granted = await adapter.requestAccess(_alex);

      expect(requester.requests, 1);
      expect(granted.media, LibraryAccess.limited);
      expect(granted.location, isTrue);
      expect(library.enumerations, 0, reason: 'asking is not scanning');
    });

    test('does not prompt for an account that is not signed in', () async {
      await expectLater(
        adapter.requestAccess(_bea),
        throwsA(isA<OnboardingSessionChanged>()),
      );

      expect(requester.requests, 0);
    });

    test('an answer after the session changed is refused', () async {
      requester.gate = Completer<void>();
      final result = expectLater(
        adapter.requestAccess(_alex),
        throwsA(isA<OnboardingSessionChanged>()),
      );
      await pumpEventQueue();
      expect(requester.requests, 1);

      signedIn = null; // signed out while the system prompt was up
      requester.gate!.complete();

      await result;
    });
  });

  group('the settings', () {
    test('opens the app settings, and nothing else', () async {
      await adapter.showSettings();

      expect(settings.opened, 1);
      expect(library.accessReads, 0);
      expect(library.enumerations, 0);
      expect(requester.requests, 0);
    });

    test('a second press while it opens does not open it twice', () async {
      settings.gate = Completer<void>();
      final first = adapter.showSettings();
      final second = adapter.showSettings();

      settings.gate!.complete();
      await Future.wait([first, second]);

      expect(settings.opened, 1);
    });

    test('a failure is the same failure each time, never hidden', () async {
      settings.failure = StateError('no');

      await expectLater(
        adapter.showSettings(),
        throwsA(isA<LibraryPlatformFailed>()),
      );
      settings.failure = null;
      await adapter.showSettings();
      expect(settings.opened, 2, reason: 'a failed open is not remembered');
    });
  });

  group('counting', () {
    test(
      'counts photos and videos from a day on, the day itself included',
      () async {
        final count = await adapter.countItems(_ask(_alex, since: day));

        // a (photo), b (video) are on the day; c is a second before; d, e are older.
        expect(count, 2);
      },
    );

    test('an item taken at the very start of the day is in, a millisecond '
        'before is out', () async {
      library.items = [
        _photo('x', day),
        _photo('y', day.subtract(const Duration(milliseconds: 1))),
      ];

      expect(await adapter.countItems(_ask(_alex, since: day)), 1);
    });

    test('without videos only photos count', () async {
      expect(
        await adapter.countItems(_ask(_alex, since: day, videos: false)),
        1,
      );
    });

    test('all time counts every item, an item without a taken date by its '
        'modified date', () async {
      expect(await adapter.countItems(_ask(_alex)), 5);
      expect(
        await adapter.countItems(
          _ask(_alex, since: day.subtract(const Duration(days: 10))),
        ),
        5,
      );
      expect(
        await adapter.countItems(
          _ask(_alex, since: day.subtract(const Duration(days: 8))),
        ),
        4,
        reason: 'e was modified nine days before the day',
      );
    });

    test('reads metadata only: one enumeration, no content opened', () async {
      await adapter.countItems(_ask(_alex));

      expect(library.enumerations, 1);
      expect(library.opens, 0);
    });

    test('under a partial grant it counts what the person selected', () async {
      library.level = LibraryAccess.limited;
      library.items = library.items.take(2).toList();

      expect(await adapter.countItems(_ask(_alex)), 2);
    });

    test('an empty library counts nothing', () async {
      library.items = [];

      expect(await adapter.countItems(_ask(_alex)), 0);
    });

    test('requests that overlap share one enumeration and each get their own '
        'number', () async {
      library.enumerationGate = Completer<void>();
      final all = adapter.countItems(_ask(_alex));
      final today = adapter.countItems(_ask(_alex, since: day));
      final photos = adapter.countItems(_ask(_alex, since: day, videos: false));
      await pumpEventQueue();

      library.enumerationGate!.complete();

      expect(await Future.wait([all, today, photos]), [5, 2, 1]);
      expect(library.enumerations, 1);
    });

    test(
      'a request after the pass ended looks again: nothing is kept',
      () async {
        await adapter.countItems(_ask(_alex));
        library.items = [..._more, ...library.items];

        expect(await adapter.countItems(_ask(_alex)), 6);
        expect(library.enumerations, 2);
      },
    );

    test('is not answered for an account that is not signed in', () async {
      await expectLater(
        adapter.countItems(_ask(_bea)),
        throwsA(isA<OnboardingSessionChanged>()),
      );

      expect(library.accessReads, 0);
      expect(library.enumerations, 0);
    });

    for (final media in [
      LibraryAccess.denied,
      LibraryAccess.restricted,
      LibraryAccess.notDetermined,
    ]) {
      test('without access ($media) nothing is enumerated', () async {
        library.level = media;

        await expectLater(
          adapter.countItems(_ask(_alex)),
          throwsA(
            isA<BackupCountUnavailable>().having(
              (e) => e.access,
              'access',
              media,
            ),
          ),
        );
        expect(library.enumerations, 0);
      });
    }

    test('access revoked while it counts: no number is given', () async {
      library.enumerationGate = Completer<void>();
      library.gateBefore = 2;
      final result = expectLater(
        adapter.countItems(_ask(_alex)),
        throwsA(isA<BackupCountUnavailable>()),
      );
      await pumpEventQueue();

      library.level = LibraryAccess.denied;
      library.enumerationGate!.complete();

      await result;
    });

    for (final (label, before, after) in [
      ('all to some', LibraryAccess.full, LibraryAccess.limited),
      ('some to all', LibraryAccess.limited, LibraryAccess.full),
    ]) {
      test('access changing from $label while it counts gives no number, '
          'and a fresh count is allowed', () async {
        library.level = before;
        library.enumerationGate = Completer<void>();
        library.gateBefore = 2;
        final first = expectLater(
          adapter.countItems(_ask(_alex)),
          throwsA(
            isA<BackupAccessChanged>()
                .having((e) => e.before, 'before', before)
                .having((e) => e.after, 'after', after),
          ),
        );
        await pumpEventQueue();

        library.level = after;
        library.items = library.items.take(3).toList();
        library.enumerationGate!.complete();
        await first;

        expect(await adapter.countItems(_ask(_alex)), 3);
        expect(library.enumerations, 2);
        expect(library.mostActive, 1);
      });

      test(
        'a request that joined that pass gets the same refusal ($label)',
        () async {
          library.level = before;
          library.enumerationGate = Completer<void>();
          final a = expectLater(
            adapter.countItems(_ask(_alex)),
            throwsA(isA<BackupAccessChanged>()),
          );
          final b = expectLater(
            adapter.countItems(_ask(_alex, since: day)),
            throwsA(isA<BackupAccessChanged>()),
          );
          await pumpEventQueue();

          library.level = after;
          library.enumerationGate!.complete();

          await a;
          await b;
          expect(library.enumerations, 1);
        },
      );
    }

    test(
      'access revoked after the pass, before the answer, is refused too',
      () async {
        library.enumerationGate = Completer<void>();
        final first = adapter.countItems(_ask(_alex));
        await pumpEventQueue();
        final second = expectLater(
          adapter.countItems(_ask(_alex, since: day)),
          throwsA(isA<BackupCountUnavailable>()),
        );
        library.level = LibraryAccess.denied;
        library.enumerationGate!.complete();

        await expectLater(first, throwsA(isA<BackupCountUnavailable>()));
        await second;
      },
    );

    test('a failure mid-way names only its type and the next request starts '
        'clean', () async {
      library.failure = StateError('secret path /DCIM/x');
      library.failAfter = 2;

      await expectLater(
        adapter.countItems(_ask(_alex)),
        throwsA(
          isA<LibraryPlatformFailed>().having(
            (e) => e.toString(),
            'text',
            isNot(contains('secret')),
          ),
        ),
      );

      library.failure = null;
      expect(await adapter.countItems(_ask(_alex)), 5);
      expect(library.mostActive, 1);
    });

    test(
      'an access read that fails is a count failure, not a number',
      () async {
        final failing = _FailingAccess();
        final broken = PhotosBackupOnboardingLibrary(
          access: BackupAccessFlow(
            source: failing,
            location: location,
            requester: requester,
          ),
          source: failing,
          settings: settings,
          currentScope: () => _alex,
        );

        await expectLater(
          broken.countItems(_ask(_alex)),
          throwsA(isA<LibraryPlatformFailed>()),
        );
      },
    );
  });

  group('across a session change', () {
    test(
      'the pass of the account that left stops, and its answer is refused',
      () async {
        library.items = [
          for (var i = 0; i < 50; i++)
            _photo('p$i', day.add(Duration(minutes: i))),
        ];
        library.enumerationGate = Completer<void>();
        library.gateBefore = 3;
        final old = expectLater(
          adapter.countItems(_ask(_alex)),
          throwsA(isA<OnboardingSessionChanged>()),
        );
        await pumpEventQueue();

        signedIn = _bea;
        library.enumerationGate!.complete();
        await old;

        expect(library.yielded, lessThan(10), reason: 'it stopped reading');
        expect(library.active, 0);
      },
    );

    test(
      'the next account counts after the old pass ended, never beside it',
      () async {
        library.enumerationGate = Completer<void>();
        library.gateBefore = 1;
        final old = expectLater(
          adapter.countItems(_ask(_alex)),
          throwsA(isA<OnboardingSessionChanged>()),
        );
        await pumpEventQueue();

        signedIn = _bea;
        final next = adapter.countItems(_ask(_bea));
        await pumpEventQueue();
        expect(library.enumerations, 1, reason: 'one enumeration at a time');

        library.enumerationGate!.complete();
        await old;

        expect(await next, 5);
        expect(library.enumerations, 2);
        expect(library.mostActive, 1);
      },
    );

    test('a count of the old account joins nothing of the new one', () async {
      library.enumerationGate = Completer<void>();
      final old = adapter.countItems(_ask(_alex));
      await pumpEventQueue();
      final oldResult = expectLater(
        old,
        throwsA(isA<OnboardingSessionChanged>()),
      );

      signedIn = _bea;
      library.enumerationGate!.complete();
      await oldResult;
      expect(await adapter.countItems(_ask(_bea)), 5);
    });
  });

  group('settings behind the denied screen, through the real adapter', () {
    Future<void> pumpDenied(
      WidgetTester tester, {
      AccountScope scope = _alex,
    }) async {
      tester.view.physicalSize = const Size(800, 2400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      library.level = LibraryAccess.denied;
      final ports = adapter.ports(
        suggestedDeviceName: (_) => 'Pixel 8',
        registerDevice: (_) async => fail('registers nothing'),
        startFirstRun: (_) async => fail('starts nothing'),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: PhotosBackupOnboarding(
              scope: scope,
              ports: ports,
              onFinished: (_) {},
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump();
    }

    final open = find.byKey(
      const ValueKey('photos-backup-onboarding-settings'),
    );
    final again = find.byKey(
      const ValueKey('photos-backup-onboarding-check-again'),
    );

    testWidgets(
      'a failure is said, no error escapes, and a retry or a check works',
      (tester) async {
        await pumpDenied(tester);
        settings.failure = StateError('no');

        await tester.tap(open);
        await tester.pump();
        await tester.pump();

        expect(find.textContaining('could not be opened'), findsOneWidget);
        settings.failure = null;
        await tester.tap(open);
        await tester.pump();
        await tester.pump();
        expect(settings.opened, 2);
        expect(find.textContaining('could not be opened'), findsNothing);

        library.level = LibraryAccess.full;
        await tester.tap(again);
        await tester.pump();
        await tester.pump();
        expect(find.text('Set up backup'), findsWidgets);
      },
    );

    testWidgets('a press while it opens is one open, and a session change '
        'drops the late answer', (tester) async {
      await pumpDenied(tester);
      settings.gate = Completer<void>();
      settings.failure = StateError('late');

      await tester.tap(open);
      await tester.pump();
      await tester.tap(open, warnIfMissed: false);
      await tester.pump();
      expect(settings.opened, 1);

      signedIn = _bea;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: PhotosBackupOnboarding(
              scope: _bea,
              ports: adapter.ports(
                suggestedDeviceName: (_) => 'Pixel 8',
                registerDevice: (_) async {},
                startFirstRun: (_) async {},
              ),
              onFinished: (_) {},
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump();
      settings.gate!.complete(); // the open of Alex, answered late, failing
      await tester.pump();
      await tester.pump();

      expect(find.textContaining('could not be opened'), findsNothing);
      expect(open, findsOneWidget);
    });
  });

  group('behind the onboarding flow', () {
    testWidgets(
      'permission, then a count for the form, through the real adapter',
      (tester) async {
        tester.view.physicalSize = const Size(800, 2400);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        library.level = LibraryAccess.notDetermined;
        requester = _Requester(() => library.level = LibraryAccess.full);
        adapter = PhotosBackupOnboardingLibrary(
          access: BackupAccessFlow(
            source: library,
            location: location,
            requester: requester,
          ),
          source: library,
          settings: settings,
          currentScope: () => signedIn,
        );
        var registered = 0;
        var started = 0;
        final ports = adapter.ports(
          suggestedDeviceName: (_) => 'Pixel 8',
          registerDevice: (_) async => registered++,
          startFirstRun: (_) async => started++,
        );

        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: Scaffold(
              body: PhotosBackupOnboarding(
                scope: _alex,
                ports: ports,
                onFinished: (_) {},
                now: () => day.add(const Duration(hours: 14)).toLocal(),
              ),
            ),
          ),
        );
        await tester.runAsync(pumpEventQueue);
        await tester.pump();
        expect(requester.requests, 0, reason: 'it only looked');

        await tester.tap(
          find.byKey(const ValueKey('photos-backup-onboarding-allow')),
        );
        await tester.runAsync(pumpEventQueue);
        await tester.pump();
        await tester.runAsync(pumpEventQueue);
        await tester.pump();

        expect(requester.requests, 1);
        expect(find.textContaining('items'), findsWidgets);
        expect(library.enumerations, 1, reason: 'one scan for the form');
        expect(library.opens, 0);
        expect(registered, 0);
        expect(started, 0);
      },
    );
  });
}

final List<LibraryAsset> _more = [_photo('new', DateTime.utc(2027, 1, 1))];

final class _FailingAccess implements LibrarySource {
  @override
  Future<LibraryAccess> access() async => throw StateError('no');

  @override
  Stream<LibraryAsset> assets() => const Stream.empty();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      const Stream.empty();
}
