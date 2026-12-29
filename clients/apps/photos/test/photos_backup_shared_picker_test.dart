// Picking iCloud Shared Albums (mobile-apps 46.3, A37): a segment of their own, never ticked for
// the person, covered as a whole by "All photos" (A40), and the count of ticked albums stays in sight.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/photos_backup_album_choice.dart';
import 'package:stube_ui/stube_ui.dart';

const _mine = [LibraryAlbum(id: 'camera', name: 'Camera', count: 3)];
const _auto = [
  LibraryAlbum(id: 'videos', name: 'Videos', count: 1, automatic: true),
];
const _trip = [LibraryAlbum(id: 'trip', name: 'Trip', count: 2)];
const _line =
    'iCloud may keep smaller copies here, and albums can contain other people’s '
    'photos.';

final class _Choice extends StatefulWidget {
  const _Choice(this.albums, {this.picked, this.shared = const {}, super.key});

  final BackupSetupAlbums albums;
  final Set<String>? picked;
  final Set<String> shared;

  @override
  State<_Choice> createState() => _ChoiceState();
}

class _ChoiceState extends State<_Choice> {
  late Set<String>? picked = widget.picked;
  late Set<String> shared = widget.shared;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    child: PhotosBackupAlbumChoice(
      albums: widget.albums,
      picked: picked,
      onChanged: (value) => setState(() => picked = value),
      sharedPicked: shared,
      onSharedChanged: (value) => setState(() => shared = value),
    ),
  );
}

void main() {
  BackupSetupAlbums albums({
    List<LibraryAlbum> own = const [..._mine, ..._auto],
    List<LibraryAlbum>? shared = _trip,
    bool hasShared = true,
    Map<String, int> unread = const {},
  }) => BackupSetupAlbums(
    unread: () async => unread,
    list: () async => own,
    cover: (_) async => null,
    shared: hasShared ? () async => shared : null,
  );

  Future<_ChoiceState> pump(
    WidgetTester tester,
    Widget child, {
    double textScale = 1,
  }) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: MediaQuery(
          data: MediaQueryData(textScaler: TextScaler.linear(textScale)),
          child: Scaffold(body: child),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return tester.state<_ChoiceState>(find.byType(_Choice));
  }

  Finder album(String id) => find.byKey(ValueKey(('photos-backup-album', id)));
  bool? ticked(WidgetTester tester, String id) =>
      tester.widget<CheckboxListTile>(album(id)).value;
  Finder segment(String label) => find.descendant(
    of: find.byType(SegmentedButton<BackupAlbumSegment>),
    matching: find.text(label),
  );

  testWidgets('all_photos_says_it_takes_every_shared_album', (tester) async {
    await pump(tester, _Choice(albums()));

    expect(
      find.textContaining('Your library and every shared album.'),
      findsOneWidget,
    );
    expect(album('trip'), findsNothing);
    expect(album('camera'), findsNothing);

    await pump(tester, _Choice(albums(hasShared: false), key: UniqueKey()));
    expect(find.textContaining('shared album'), findsNothing);
  });

  testWidgets('an_album_says_what_could_not_be_read', (tester) async {
    await pump(
      tester,
      _Choice(
        albums(own: const [], unread: {'trip': 1}),
        picked: const {},
        shared: const {'trip'},
      ),
    );

    expect(
      find.text('2 items · 1 couldn’t be read from iCloud'),
      findsOneWidget,
    );
  });

  testWidgets('ticks_survive_switching_the_choice', (tester) async {
    final state = await pump(
      tester,
      _Choice(albums(), picked: const {}, shared: const {'trip'}),
    );

    await tester.tap(find.text('All photos'));
    await tester.pumpAndSettle();
    expect(state.picked, isNull);
    expect(album('trip'), findsNothing);
    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    await tester.tap(segment('Shared'));
    await tester.pumpAndSettle();

    expect(state.shared, {'trip'});
    expect(ticked(tester, 'trip'), isTrue);
  });

  testWidgets('a_single_group_has_no_control', (tester) async {
    await pump(
      tester,
      _Choice(albums(own: _mine, hasShared: false), picked: const {}),
    );

    expect(find.byType(SegmentedButton<BackupAlbumSegment>), findsNothing);
    expect(album('camera'), findsOneWidget);
    expect(find.textContaining('iCloud'), findsNothing);
  });

  testWidgets('the_count_covers_hidden_segments', (tester) async {
    await pump(tester, _Choice(albums(), picked: const {}));
    expect(find.text('No albums selected'), findsOneWidget);
    expect(album('trip'), findsNothing);

    await tester.tap(album('camera'));
    await tester.tap(segment('Shared'));
    await tester.pumpAndSettle();
    expect(find.text('1 album selected'), findsOneWidget);
    expect(find.text(_line), findsOneWidget);
    await tester.tap(album('trip'));
    await tester.tap(segment('Automatic'));
    await tester.pumpAndSettle();

    expect(find.text('2 albums selected'), findsOneWidget);
    expect(album('videos'), findsOneWidget);
  });

  testWidgets('segments_fit_large_text', (tester) async {
    tester.view.physicalSize = const Size(320, 640) * 3;
    tester.view.devicePixelRatio = 3;
    addTearDown(tester.view.reset);
    final handle = tester.ensureSemantics();

    await pump(tester, _Choice(albums(), picked: const {}), textScale: 2);

    expect(tester.takeException(), isNull);
    for (final label in ['My albums', 'Shared', 'Automatic']) {
      expect(segment(label), findsOneWidget);
      // Whole, not cut off.
      expect(tester.getSize(segment(label)).width, lessThan(320));
    }
    expect(
      tester.getSemantics(segment('My albums')),
      isSemantics(isSelected: true, label: 'My albums'),
    );
    handle.dispose();
  });

  testWidgets('limited access says shared albums are not listed', (
    tester,
  ) async {
    await pump(tester, _Choice(albums(shared: null), picked: const {}));

    expect(
      find.text(
        'Shared albums aren’t listed while Stube can only see selected photos.',
      ),
      findsOneWidget,
    );
    expect(segment('Shared'), findsNothing);
  });

  testWidgets('a ticked shared album that is gone can be taken out', (
    tester,
  ) async {
    final state = await pump(
      tester,
      _Choice(
        albums(own: const [], shared: const []),
        picked: const {},
        shared: const {'gone'},
      ),
    );
    expect(find.text('A shared album no longer on this phone'), findsOneWidget);

    await tester.tap(album('gone'));
    await tester.pumpAndSettle();

    expect(state.shared, isEmpty);
  });

  for (final (name, list, message) in [
    (
      'with access to selected photos only',
      () async => null,
      'Shared albums aren’t listed while Stube can only see selected photos.',
    ),
    (
      'when listing them fails',
      () async => throw StateError('no list'),
      'Your shared albums could not be listed.',
    ),
  ]) {
    testWidgets('ticks stay in sight and can be removed $name', (tester) async {
      final state = await pump(
        tester,
        _Choice(
          BackupSetupAlbums(
            list: () async => _mine,
            cover: (_) async => null,
            shared: list,
          ),
          picked: const {},
          shared: const {'trip'},
        ),
      );
      expect(find.text(message), findsOneWidget);
      expect(find.text('1 album selected'), findsOneWidget);
      await tester.tap(segment('Shared'));
      await tester.pumpAndSettle();
      expect(find.text('A shared album Stube can’t see now'), findsOneWidget);
      expect(ticked(tester, 'trip'), isTrue);

      await tester.tap(album('trip'));
      await tester.pumpAndSettle();

      expect(state.shared, isEmpty);
      expect(find.text(message), findsOneWidget);
    });
  }
}
