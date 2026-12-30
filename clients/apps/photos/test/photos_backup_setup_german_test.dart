// The first setup of the backup in German, with "du" and with "Sie": every step of the flow is
// opened and none of it is left in English.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/library_source.dart'
    show LibraryAccess, LibraryAlbum;
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/texts/backup_setup_words.dart';
import 'package:photos/texts/backup_setup_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/german_screen.dart';
import 'support/onboarding_ports.dart';

const _anna = ExistingDeviceFolder(
  id: 'stube:files:folder:00000000-0000-4000-8000-000000000001',
  name: 'Anna',
);

void main() {
  late FakePorts fake;

  setUp(() => fake = FakePorts());

  test('the_access_lead_says_who_reads_the_photos', () {
    expect(
      const EnglishBackupSetupWords().explanation('iPhone'),
      endsWith('Next, your iPhone asks which ones Stube Photos may read.'),
    );
    expect(
      const GermanBackupSetupWords(formal: false).explanation('iPhone'),
      endsWith('Gleich fragt dein iPhone, welche Stube Photos lesen darf.'),
    );
    expect(
      const GermanBackupSetupWords(formal: true).explanation('iPhone'),
      endsWith('Gleich fragt Ihr iPhone, welche Stube Photos lesen darf.'),
    );
  });

  test('every_reason_says_sie_when_asked_to', () {
    const words = GermanBackupSetupWords(formal: true);
    final said = [
      for (final problem in SavedSetupProblem.values)
        words.savedProblem(problem),
      for (final problem in DeviceFoldersProblem.values)
        words.earlierUnknown(problem, 'iPhone'),
      for (final media in LibraryAccess.values)
        for (final location in [true, false])
          words.access(access(media, location: location), 'iPhone'),
      for (final beforeStart in [true, false])
        words.accessChanged(beforeStart: beforeStart),
      words.locationExplanation,
      words.locationTitle,
      words.explanation('iPhone'),
      words.allPhotos,
      words.allPhotosMeans,
      words.selectedPhotos,
      words.selectedPhotosMeans,
      words.dontAllow,
      words.dontAllowMeans,
      words.folderGone,
      words.nameTaken('Anna'),
      words.pickAnAlbum,
      words.noCountYet,
      words.withheld(1, alone: true),
      words.noEarlier,
    ];
    expect(said.where(isInformalOrEnglish), isEmpty);
  });

  Finder key(String name) => find.byKey(ValueKey('photos-$name'));

  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    Future<void> open(
      WidgetTester tester,
      LibraryAccess first, {
      bool location = true,
      int? selected,
    }) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: StubeTranslated(
            child: Scaffold(
              body: PhotosBackupOnboarding(
                scope: const AccountScope(
                  server: 'https://home.example',
                  account: 'alex',
                ),
                ports: fake.ports,
                onFinished: (_) {},
                now: () => DateTime(2026, 12, 19, 14),
              ),
            ),
          ),
        ),
      );
      expectGerman(tester, formal: formal);
      fake.reads.last.complete(
        access(first, location: location, selected: selected),
      );
      await tester.pump();
      expectGerman(tester, formal: formal);
    }

    Future<void> press(WidgetTester tester, String name) async {
      await tester.ensureVisible(key(name));
      await tester.pump();
      await tester.tap(key(name));
      await tester.pump();
      expectGerman(tester, formal: formal);
    }

    group('${language.name}_at_text_scale_$scale', () {
      testWidgets('the_way_to_access_is_in_german', (tester) async {
        fake.settingsFailure = StateError('no');
        await open(tester, LibraryAccess.notDetermined);
        expect(
          find.text(
            formal
                ? 'Sichern Sie Ihre Fotos und Videos'
                : 'Sichere deine Fotos und Videos',
          ),
          findsOneWidget,
        );

        await press(tester, 'backup-onboarding-allow');
        fake.requests.single.complete(access(LibraryAccess.denied));
        await tester.pump();
        expect(
          find.textContaining('Der Zugriff auf Fotos und Videos ist aus.'),
          findsOneWidget,
        );

        await press(tester, 'backup-onboarding-settings');
        await tester.pump();
        expect(
          find.textContaining('konnten nicht geöffnet werden'),
          findsOneWidget,
        );
        expectGerman(tester, formal: formal);

        await press(tester, 'backup-onboarding-check-again');
        fake.reads.last.completeError(StateError('no'));
        await tester.pump();
        expect(find.textContaining('konnte nicht geprüft'), findsOneWidget);
        expectGerman(tester, formal: formal);
      });

      testWidgets('the_form_is_in_german', (tester) async {
        fake
          ..albums = const [
            LibraryAlbum(id: 'camera', name: 'Kamera', count: 2),
          ]
          ..automaticPhone = 'phone';
        await open(tester, LibraryAccess.limited, location: false, selected: 3);
        expect(
          find.textContaining('nur 3 ausgewählte Fotos und Videos'),
          findsOneWidget,
        );
        await tester.pumpAndSettle();
        fake.countReplies.last.complete(12);
        await tester.pumpAndSettle();
        expect(find.text('12 Fotos und Videos insgesamt'), findsOneWidget);

        await press(tester, 'backup-setup-from-today');
        expect(find.text('Ab heute (19. Dezember 2026)'), findsOneWidget);
        fake.countReplies.last.completeError(StateError('no'));
        await tester.pump();
        expectGerman(tester, formal: formal);

        await tester.ensureVisible(key('backup-setup-name'));
        await tester.enterText(key('backup-setup-name'), 'a/b');
        await tester.pump();
        expect(
          find.text('Ein Name darf „/“ und „\\“ nicht enthalten.'),
          findsOneWidget,
        );
        await tester.enterText(key('backup-setup-name'), 'Pixel 8');
        await tester.pump();

        await press(tester, 'backup-setup-submit');
        fake.registerReplies.single.completeError(StateError('no'));
        await tester.pump();
        await tester.pump();
        expect(
          find.textContaining('konnte nicht eingerichtet werden'),
          findsOneWidget,
        );
        expectGerman(tester, formal: formal);

        await press(tester, 'backup-setup-submit');
        fake.registerReplies.last.completeError(
          OnboardingAccessBroadened(access(LibraryAccess.full)),
        );
        await tester.pump();
        expect(
          find.textContaining('hat sich geändert, während'),
          findsOneWidget,
        );
        expectGerman(tester, formal: formal);

        await press(tester, 'backup-setup-submit');
        fake.registerReplies.last.complete();
        await tester.pump();
        expectGerman(tester, formal: formal);
        fake.startReplies.single.completeError(StateError('no'));
        await tester.pump();
        expect(find.textContaining('hat nicht begonnen'), findsOneWidget);
        expectGerman(tester, formal: formal);
      });

      testWidgets('an_earlier_backup_is_continued_in_german', (tester) async {
        fake
          ..withContinuing = true
          ..withContinueStart = true;
        await open(tester, LibraryAccess.full);
        fake.finds.last.complete(
          const DeviceFoldersUnknown(DeviceFoldersProblem.shared),
        );
        await tester.pump();
        expectGerman(tester, formal: formal);

        await press(tester, 'existing-folder-retry');
        fake.finds.last.complete(
          const DeviceFoldersFound([_anna], withheld: 2),
        );
        await tester.pump();
        expect(find.text('Sicherung von Anna fortsetzen'), findsOneWidget);
        expect(
          find.textContaining('2 andere Ordner können nicht'),
          findsOneWidget,
        );
        expectGerman(tester, formal: formal);

        await press(tester, 'existing-folder-continue-${_anna.id}');
        expect(find.text('Diese Sicherung fortsetzen'), findsOneWidget);
        await press(tester, 'backup-setup-submit');
        fake.prepareReplies.single.completeError(
          const OnboardingContinuePinned(),
        );
        await tester.pump();
        expect(
          find.textContaining('„Anna“ kann gerade nicht fortgesetzt werden'),
          findsOneWidget,
        );
        expectGerman(tester, formal: formal);
      });
    });
  }
}
