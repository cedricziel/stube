// A PDF shared to Hub (mobile-apps task 26.2d): the review before anything is copied, the choice
// of module, the upload once Send is chosen and the cleanup when the share ends any other way.
// The controller is driven directly where only its rules matter, and through the real shell where
// the screen, the household and the inbox take part.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/sharing/share_review.dart';
import 'package:general/sharing/share_upload.dart';
import 'package:general/sharing/shared_files.dart';
import 'package:general/sharing/shared_uploads_host.dart';
import 'package:general/texts/transfers_texts.dart';
import 'package:general/texts/transfers_texts_de.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';
import 'support/german_screen.dart';
import 'support/household_server.dart';

const english = EnglishTransfersTexts();

List<int> pdf(String body) => utf8.encode('%PDF-1.7\n$body');

/// The platform's side of a share: it keeps the files and copies one on request.
class FakeSource implements SharedFilesSource {
  FakeSource(this.temp, this.contents, {this.type = 'application/pdf'});

  final Directory temp;
  final List<List<int>> contents;
  final String type;

  /// Holds [describe] until it completes.
  Completer<void>? reading;
  var describes = 0;
  var stages = 0;
  var discards = 0;

  @override
  Stream<void> get arrivals => const Stream.empty();

  @override
  Future<SharedFilesAnnouncement?> take() async =>
      SharedFilesAnnouncement(generation: 1, count: contents.length);

  @override
  Future<List<SharedFileInfo>?> describe(int generation) async {
    describes++;
    await reading?.future;
    return [
      for (var i = 0; i < contents.length; i++)
        SharedFileInfo(
          index: i,
          name: contents.length == 1 ? 'report.pdf' : 'report-$i.pdf',
          type: type,
          size: contents[i].length,
        ),
    ];
  }

  @override
  Future<StagedCopy?> stage(int generation, int index) async {
    stages++;
    final file = File('${temp.path}/$generation-$index');
    await file.writeAsBytes(contents[index]);
    return StagedCopy(file, contents[index].length);
  }

  @override
  Future<void> discard() async {
    discards++;
    if (!temp.existsSync()) return;
    for (final e in temp.listSync()) {
      e.deleteSync();
    }
  }

  int get copies => temp.listSync().length;
}

class FakeHost implements SharedUploadsHost {
  FakeHost({this.takes = const {'files', 'notes'}});

  final Set<String> takes;
  final received = <SharedUploadsHandoff>[];
  bool accepting = true;

  @override
  bool accepts(Map<String, Object?> manifest, String moduleId, String path) =>
      takes.contains(moduleId) &&
      path == (moduleId == 'files' ? '/save' : '/attach');

  @override
  Future<bool> receive(SharedUploadsHandoff handoff) async {
    received.add(handoff);
    return accepting;
  }
}

UploadCompleted done(String blake3, int size) => UploadCompleted(
  BlobUploadCompletion(
    blake3: blake3,
    claimExpiresAt: DateTime.utc(2031),
    sha256: 'aa' * 32,
    size: size,
    uploadId: 'upload-1',
  ),
);

Map<String, Object?> manifestWith(
  List<Map<String, Object?>> targets, {
  String household = homeId,
}) => {
  'household': {'id': household, 'name': 'Flat'},
  'modules': [
    {
      'id': 'files',
      'authorized': true,
      'bundle': {'contract': '^1'},
      'surface': {
        'nav': {'name': 'Files', 'icon': 'folder'},
        'routes': filesRoutes,
        'open_with': <Object>[],
        'share_targets': targets,
      },
    },
  ],
};

const filesTarget = {'mime': '*/*', 'route': '/files/save'};

void main() {
  late Directory temp;

  setUp(() => temp = Directory.systemTemp.createTempSync('share-review'));
  tearDown(() => temp.deleteSync(recursive: true));

  group('the controller', () {
    late FakeHost host;
    late FakeSource source;
    var uploads = 0;
    var current = true;
    Map<String, Object?> manifest = manifestWith([filesTarget]);
    Future<UploadResult> Function()? answer;

    setUp(() {
      host = FakeHost();
      source = FakeSource(temp, [pdf('one')]);
      uploads = 0;
      current = true;
      manifest = manifestWith([filesTarget]);
      answer = null;
    });

    ShareReview review() => ShareReview(
      offer: SharedFilesOffer(
        source,
        const SharedFilesAnnouncement(generation: 1, count: 1),
      ),
      householdId: homeId,
      readManifest: () async => manifest,
      host: host,
      uploader:
          ({
            required itemKey,
            required blake3,
            required size,
            required source,
            cancel,
          }) async {
            uploads++;
            return answer != null ? await answer!() : done(blake3, size);
          },
      isCurrent: () => current,
    );

    test('nothing_is_copied_or_uploaded_before_send', () async {
      final r = review();
      await r.load();

      expect(r.step, ShareReviewStep.ready);
      expect(r.files.single.name, 'report.pdf');
      expect(r.selected!.moduleId, 'files');
      expect(r.householdName, 'Flat');
      expect(source.stages, 0);
      expect(uploads, 0);
      expect(host.received, isEmpty);
    });

    test('send_uploads_once_and_hands_the_claims_to_the_host', () async {
      final r = review();
      await r.load();

      await r.send();

      expect(r.step, ShareReviewStep.done);
      expect(uploads, 1);
      expect(source.stages, 1);
      final handoff = host.received.single;
      expect(handoff.moduleId, 'files');
      expect(handoff.path, '/save');
      expect(handoff.householdId, homeId);
      expect(handoff.uploads.single.size, pdf('one').length);
      expect('$handoff', isNot(contains(temp.path)));
      expect(source.copies, 0);
      await r.send();
      expect(uploads, 1, reason: 'a second Send after it is done does nothing');
    });

    test('no_matching_module_uploads_nothing', () async {
      manifest = manifestWith(const []);
      final r = review();
      await r.load();

      expect(r.step, ShareReviewStep.noTarget);
      expect(r.message(english), 'No module accepts this type.');
      expect(r.canSend, isFalse);
      await r.send();
      expect(uploads, 0);
      expect(source.stages, 0);
      expect(source.discards, 1, reason: 'the platform forgot the share');
    });

    test('a_module_the_host_cannot_take_is_not_offered', () async {
      host = FakeHost(takes: const {});
      final r = review();
      await r.load();

      expect(r.step, ShareReviewStep.noTarget);
      expect(uploads, 0);
    });

    test('a_manifest_for_another_household_is_not_used', () async {
      manifest = manifestWith([filesTarget], household: cabinId);
      final r = review();
      await r.load();

      expect(r.step, ShareReviewStep.unavailable);
      expect(uploads, 0);
    });

    test(
      'a_type_hub_does_not_take_is_refused_before_the_server_is_asked',
      () async {
        source = FakeSource(temp, [pdf('x')], type: 'image/png');
        var asked = false;
        final r = ShareReview(
          offer: SharedFilesOffer(
            source,
            const SharedFilesAnnouncement(generation: 1, count: 1),
          ),
          householdId: homeId,
          readManifest: () async {
            asked = true;
            return manifest;
          },
          host: host,
          uploader: ({
            required itemKey,
            required blake3,
            required size,
            required source,
            cancel,
          }) async => throw StateError('never'),
          isCurrent: () => true,
        );

        await r.load();

        expect(r.step, ShareReviewStep.notSupported);
        expect(asked, isFalse);
      },
    );

    test('quota_exceeded_shows_scope_and_stays', () async {
      answer = () async => UploadServerFailure(
        status: 507,
        problemType: 'urn:stube:problem:insufficient-storage',
        scope: 'household',
      );
      final r = review();
      await r.load();

      await r.send();

      expect(r.step, ShareReviewStep.stopped);
      expect(r.message(english), contains('household'));
      expect(
        r.canSend,
        isTrue,
        reason: 'the person can free space and send again',
      );
      expect(host.received, isEmpty, reason: 'the module is not opened');
      await r.cancel();
      expect(source.copies, 0);
    });

    test(
      'a_host_that_cannot_take_the_files_leaves_the_review_open_to_try_again',
      () async {
        host.accepting = false;
        final r = review();
        await r.load();

        await r.send();
        expect(r.step, ShareReviewStep.stopped);
        expect(r.message(english), contains('Files'));
        host.accepting = true;
        await r.send();

        expect(r.step, ShareReviewStep.done);
        expect(uploads, 1, reason: 'a finished upload is not sent again');
        expect(host.received, hasLength(2));
      },
    );

    test(
      'an_account_change_during_the_upload_cancels_it_and_deletes_the_copies',
      () async {
        final gate = Completer<void>();
        answer = () async {
          await gate.future;
          return done('0' * 64, 1);
        };
        final r = review();
        await r.load();
        final sending = r.send();
        await Future<void>.delayed(const Duration(milliseconds: 50));

        current = false;
        gate.complete();
        await sending;
        await r.cancel();

        expect(r.step, ShareReviewStep.closed);
        expect(host.received, isEmpty);
        expect(source.copies, 0);
      },
    );

    test(
      'cancel_during_the_upload_deletes_the_copies_and_hands_nothing_over',
      () async {
        final gate = Completer<void>();
        answer = () async {
          await gate.future;
          return done('0' * 64, 1);
        };
        final r = review();
        await r.load();
        final sending = r.send();
        await Future<void>.delayed(const Duration(milliseconds: 50));

        final cancelled = r.cancel();
        gate.complete();
        await Future.wait([sending, cancelled]);

        expect(r.step, ShareReviewStep.closed);
        expect(host.received, isEmpty);
        expect(source.copies, 0);
        expect(source.discards, greaterThan(0));
      },
    );
  });

  group('from the shell', () {
    late Phone phone;
    late HouseholdServer server;
    late AccountSession session;
    late AccountSessions sessions;
    late FakeSource source;
    late FakeHost host;
    late SharedFilesInbox inbox;
    var uploads = <String>[];
    Future<UploadResult> Function(String key, String blake3, int size)? answer;

    setUp(() async {
      phone = await Phone.create();
      server = HouseholdServer()..filesShareTargets = [filesTarget];
      final signedIn = await signInTo(phone, server.client);
      session = signedIn.session;
      sessions = signedIn.sessions;
      source = FakeSource(temp, [pdf('one')]);
      host = FakeHost();
      inbox = SharedFilesInbox(hasHost: () => true);
      uploads = [];
      answer = null;
    });

    tearDown(() async {
      inbox.dispose();
      await phone.dispose();
    });

    Future<UploadResult> upload({
      required String itemKey,
      required String blake3,
      required int size,
      required UploadSource source,
      Future<void>? cancel,
    }) async {
      uploads.add(itemKey);
      return answer != null
          ? answer!(itemKey, blake3, size)
          : done(blake3, size);
    }

    Future<void> open(
      WidgetTester tester, {
      StubeLanguage language = StubeLanguage.english,
      double scale = 1,
    }) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server.client,
            webSession: WebSessionCleanup(FakeCookieStore()),
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
            sharedFiles: inbox,
            sharedUploads: host,
            shareUpload: upload,
          ),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(scale)),
            child: StubeLanguageScope(
              language: language,
              chosen: language,
              child: child!,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );
    }

    /// Delivers the shared file and waits for what the test asserts on next (the review page by
    /// default; null waits for nothing), failing loudly if it never comes.
    Future<void> share(
      WidgetTester tester, {
      String? shows = 'Share to Stube',
    }) async {
      await real(tester, () => inbox.receive(source));
      if (shows != null) {
        await settleOrFail(
          tester,
          done: () => find.text(shows).evaluate().isNotEmpty,
          what: 'the text "$shows"',
        );
      }
      await tester.pumpAndSettle();
    }

    Finder button(String label) => find.widgetWithText(FilledButton, label);

    testWidgets(
      'pdf_share_uploads_once_and_hands_claims_to_the_files_share_host',
      (tester) async {
        await open(tester);
        await share(tester);

        expect(find.text('Share to Stube'), findsOneWidget);
        expect(
          find.text('Send this file to Flat on home.example.org?'),
          findsOneWidget,
        );
        expect(find.text('report.pdf'), findsOneWidget);
        expect(find.text('It goes to Files.'), findsOneWidget);
        expect(source.stages, 0, reason: 'nothing is copied before Send');
        expect(uploads, isEmpty);

        await tester.tap(button('Send'));
        await settleOrFail(
          tester,
          done: () => host.received.isNotEmpty,
          what: 'the share to reach the host',
        );
        await tester.pumpAndSettle();

        expect(uploads, hasLength(1));
        expect(host.received.single.moduleId, 'files');
        expect(host.received.single.path, '/save');
        expect(host.received.single.householdId, homeId);
        expect(
          find.text('Share to Stube'),
          findsNothing,
          reason: 'the review closed',
        );
        expect(source.copies, 0);
      },
    );

    testWidgets('no_matching_module_uploads_nothing', (tester) async {
      server.filesShareTargets = [];
      await open(tester);
      await share(tester, shows: 'No module accepts this type.');

      expect(find.text('No module accepts this type.'), findsOneWidget);
      expect(button('Send'), findsNothing);
      expect(source.stages, 0);
      expect(uploads, isEmpty);
      expect(source.discards, greaterThan(0));
    });

    testWidgets('several_targets_ask_the_person', (tester) async {
      server.extraManifestModules.add({
        'id': 'notes',
        'version': '0.1.0',
        'authorized': true,
        'surface': {
          'nav': {'name': 'Notes', 'icon': 'file-text'},
          'routes': ['/notes', '/notes/attach'],
          'open_with': <Object>[],
          'share_targets': [
            {'mime': 'application/pdf', 'route': '/notes/attach'},
          ],
        },
        'bundle': {'contract': '^1'},
      });
      await open(tester);
      await share(tester, shows: 'Send to');

      expect(find.text('Send to'), findsOneWidget);
      expect(find.text('Files'), findsOneWidget);
      expect(find.text('Notes'), findsOneWidget);
      for (final (label, icon) in [
        ('report.pdf', 'file-pdf'),
        ('Files', 'folder'),
        ('Notes', 'file-text'),
      ]) {
        final row = find.widgetWithText(ListTile, label);
        expect(
          tester
              .widget<StubeIcon>(
                find.descendant(of: row, matching: find.byType(StubeIcon)),
              )
              .name,
          icon,
        );
      }
      expect(
        tester.widget<FilledButton>(button('Send')).onPressed,
        isNull,
        reason: 'nothing is chosen for the person',
      );

      await tester.tap(find.text('Notes'));
      await tester.pumpAndSettle();
      await tester.tap(button('Send'));
      await settleOrFail(
        tester,
        done: () => host.received.isNotEmpty,
        what: 'the share to reach the host',
      );

      expect(host.received.single.moduleId, 'notes');
      expect(host.received.single.path, '/attach');
    });

    for (final (language, scale) in [
      (StubeLanguage.german, 1.0),
      (StubeLanguage.germanFormal, 2.0),
    ]) {
      testWidgets('the_review_is_in_${language.name}', (tester) async {
        final formal = language == StubeLanguage.germanFormal;
        server.extraManifestModules.add({
          'id': 'notes',
          'version': '0.1.0',
          'authorized': true,
          'surface': {
            'nav': {
              'name': 'Notes',
              'icon': 'file-text',
              'names': {'de': 'Notizen'},
            },
            'routes': ['/notes', '/notes/attach'],
            'open_with': <Object>[],
            'share_targets': [
              {'mime': 'application/pdf', 'route': '/notes/attach'},
            ],
          },
          'bundle': {'contract': '^1'},
        });
        host.accepting = false;
        await open(tester, language: language, scale: scale);
        await share(tester, shows: 'Mit Stube teilen');

        expect(
          find.text('Diese Datei an „Flat“ auf home.example.org senden?'),
          findsOneWidget,
        );
        expect(find.text('Senden an'), findsOneWidget);
        expectGerman(tester, formal: formal);

        await tester.ensureVisible(find.text('Notizen'));
        await tester.tap(find.text('Notizen'));
        await tester.pumpAndSettle();
        await tester.tap(button('Senden'));
        await settleOrFail(
          tester,
          done: () =>
              find.textContaining('„Notizen“ konnte').evaluate().isNotEmpty,
          what: 'the refusal in German',
        );
        await tester.pumpAndSettle();
        expectGerman(tester, formal: formal);
      });
    }

    testWidgets('the_review_is_loading_in_german', (tester) async {
      final reading = source.reading = Completer<void>();
      await open(tester, language: StubeLanguage.german);
      await real(tester, () => inbox.receive(source));
      await settleOrFail(
        tester,
        done: () => find.byType(StubeLoading).evaluate().isNotEmpty,
        what: 'the review while it reads the file',
      );
      expect(find.text('Wird geladen'), findsOneWidget);
      expectGerman(tester);

      reading.complete();
      await settleOrFail(
        tester,
        done: () => find.text('report.pdf').evaluate().isNotEmpty,
        what: 'the review of the file',
      );
    });

    test('every_upload_problem_has_german_words', () {
      const informal = GermanTransfersTexts();
      const polite = GermanTransfersTexts(formal: true);
      for (final problem in ShareProblem.values) {
        for (final scope in [null, 'account', 'household', 'instance']) {
          expectGermanText(informal.shareProblem(problem, scope: scope));
          expectGermanText(
            polite.shareProblem(problem, scope: scope),
            formal: true,
          );
        }
      }
    });

    testWidgets('quota_exceeded_shows_scope_and_stays', (tester) async {
      answer = (_, _, _) async => UploadServerFailure(
        status: 507,
        problemType: 'urn:stube:problem:insufficient-storage',
        scope: 'account',
      );
      await open(tester);
      await share(tester);

      await tester.tap(button('Send'));
      await settleOrFail(
        tester,
        done: () =>
            find.textContaining('storage is full').evaluate().isNotEmpty,
        what: 'the storage-full message',
      );
      await tester.pumpAndSettle();

      expect(find.textContaining('Your storage is full'), findsOneWidget);
      expect(find.text('Share to Stube'), findsOneWidget, reason: 'it stays');
      expect(host.received, isEmpty);

      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(find.text('Share to Stube'), findsNothing);
      expect(source.copies, 0);
    });

    testWidgets('a_share_with_no_host_opens_no_review_and_is_forgotten', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: ModuleShell(
            session: session,
            sessions: sessions,
            httpClient: server.client,
            webSession: WebSessionCleanup(FakeCookieStore()),
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
            sharedFiles: inbox,
            shareUpload: upload,
          ),
        ),
      );
      await tester.pumpAndSettle();
      await settleOrFail(
        tester,
        done: () => find.byType(NavigationBar).evaluate().isNotEmpty,
        what: 'the signed-in shell',
      );
      await share(tester, shows: null);

      expect(find.text('Share to Stube'), findsNothing);
      expect(source.describes, 0);
      expect(source.discards, greaterThan(0));
    });

    testWidgets(
      'leaving_the_review_cancels_the_upload_and_deletes_the_copies',
      (tester) async {
        final gate = Completer<void>();
        answer = (_, blake3, size) async {
          await gate.future;
          return done(blake3, size);
        };
        await open(tester);
        await share(tester);
        await tester.tap(button('Send'));
        await settleOrFail(
          tester,
          done: () => uploads.isNotEmpty,
          what: 'the upload to start',
        );

        await tester.pageBack();
        await tester.pump();
        gate.complete();
        await tester.pumpAndSettle();

        expect(find.text('Share to Stube'), findsNothing);
        expect(host.received, isEmpty);
        expect(source.copies, 0);
      },
    );

    testWidgets('household_switch_cancels_the_upload', (tester) async {
      final gate = Completer<void>();
      answer = (_, blake3, size) async {
        await gate.future;
        return done(blake3, size);
      };
      await open(tester);
      await share(tester);
      await tester.tap(button('Send'));
      await settleOrFail(
        tester,
        done: () => uploads.isNotEmpty,
        what: 'the upload to start',
      );

      await real(tester, () => session.tokens.switchHousehold(cabinId));
      gate.complete();
      await tester.pumpAndSettle();

      expect(
        host.received,
        isEmpty,
        reason: 'the new household gets nothing of the old one',
      );
      expect(source.copies, 0);
      expect(find.text('Share to Stube'), findsNothing);
    });
  });

  group('from the real app root', () {
    late Phone phone;
    late FakeServer server;
    late FakeBrowser signInBrowser;
    late JsonWebKey key;
    late FakeSource source;

    setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));

    setUp(() async {
      phone = await Phone.create();
      signInBrowser = FakeBrowser();
      server = FakeServer(key)
        ..browser = signInBrowser
        ..modules = [module('files', name: 'Files')];
      source = FakeSource(temp, [pdf('one')]);
    });

    tearDown(() => phone.dispose());

    /// Starts the app and waits for [waitFor] (named [what]), what the test asserts on next, and
    /// fails loudly if it never comes, so a slow machine cannot reach the assertion early.
    Future<void> launch(
      WidgetTester tester, {
      required Finder waitFor,
      required String what,
    }) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        StubeApp(
          httpClient: server.client,
          openStorage: phone.open,
          secrets: phone.secrets,
          browser: signInBrowser,
          webviewCookies: FakeCookieStore(),
          debugServers: false,
          sharedFiles: source,
          themeMode: ThemeMode.light,
        ),
      );
      await settleOrFail(
        tester,
        done: () => waitFor.evaluate().isNotEmpty,
        what: what,
      );
    }

    testWidgets('a_share_no_host_can_take_is_dropped_unread', (tester) async {
      platform(TargetPlatform.android);
      await real(tester, phone.seed);

      await launch(
        tester,
        waitFor: find.byType(NavigationBar),
        what: 'the signed-in shell',
      );

      expect(find.text('Share to Stube'), findsNothing);
      expect(source.describes, 0, reason: 'no name was read');
      expect(source.stages, 0, reason: 'no byte was read');
      expect(source.discards, greaterThan(0), reason: 'the platform forgot it');
    });

    testWidgets('a_share_with_no_one_signed_in_is_dropped_and_deleted', (
      tester,
    ) async {
      platform(TargetPlatform.android);

      await launch(
        tester,
        waitFor: find.text('Connect to your Stube'),
        what: 'the welcome',
      );

      expect(find.text('Connect to your Stube'), findsOneWidget);
      expect(source.describes, 0);
      expect(source.stages, 0);
      expect(source.discards, greaterThan(0));
    });
  });
}
