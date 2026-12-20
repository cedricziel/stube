// The start day of a backup (mobile-apps 17.1): which assets of the library count. The date of an
// asset is when it was taken, or when it was last modified if the platform does not say, the
// same one the onboarding count uses, and the day itself counts. The library's order is the
// platform's nearest date, not necessarily this one, so every asset is judged on its own and
// every page is read.
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_manager_library_source.dart';
import 'package:photos/backup/since_library_source.dart';

import 'support/fake_library_source.dart';
import 'support/fake_photo_library_platform.dart' as platform;

final _since = DateTime.utc(2026, 3, 10);

LibraryAsset _asset(
  String id, {
  DateTime? taken,
  DateTime? modified,
  LibraryKind kind = LibraryKind.photo,
}) => LibraryAsset(
  localId: id,
  kind: kind,
  originalName: '$id.jpg',
  modifiedAt: modified ?? DateTime.utc(2026, 1, 1),
  takenAt: taken,
);

Future<List<String>> _ids(LibrarySource source) async => [
  await for (final a in source.assets()) a.localId,
];

void main() {
  group('the date of an asset', () {
    test('is_when_it_was_taken_and_otherwise_when_it_was_modified', () {
      final taken = DateTime.utc(2026, 5, 1);
      final modified = DateTime.utc(2026, 2, 1);
      expect(
        libraryDateOf(_asset('a', taken: taken, modified: modified)),
        taken,
      );
      expect(libraryDateOf(_asset('a', modified: modified)), modified);
    });

    test('counts_from_the_start_day_inclusive_to_the_millisecond', () {
      bool counts(DateTime when) =>
          isOnOrAfter(_since, when.millisecondsSinceEpoch);
      expect(counts(_since), isTrue);
      expect(counts(_since.add(const Duration(milliseconds: 1))), isTrue);
      expect(counts(_since.subtract(const Duration(milliseconds: 1))), isFalse);
      expect(isOnOrAfter(null, 0), isTrue, reason: 'no start day is all time');
    });
  });

  group('the library with a start day', () {
    test('keeps_the_boundary_day_and_drops_a_millisecond_before_it', () async {
      final source = SinceLibrarySource(
        FakeLibrarySource([
          _asset('after', taken: _since.add(const Duration(milliseconds: 1))),
          _asset('on', taken: _since),
          _asset(
            'before',
            taken: _since.subtract(const Duration(milliseconds: 1)),
          ),
        ]),
        _since,
      );

      expect(await _ids(source), ['after', 'on']);
    });

    test('judges_each_asset_and_goes_on_after_an_older_one', () async {
      // Not monotonic: the platform's order is its nearest date, not this one.
      final source = SinceLibrarySource(
        FakeLibrarySource([
          _asset('new1', taken: DateTime.utc(2026, 4, 1)),
          _asset('old1', taken: DateTime.utc(2026, 1, 1)),
          _asset('new2', taken: DateTime.utc(2026, 3, 20)),
          _asset('old2', taken: DateTime.utc(2025, 1, 1)),
          _asset('new3', taken: DateTime.utc(2026, 3, 10)),
        ]),
        _since,
      );

      expect(await _ids(source), ['new1', 'new2', 'new3']);
    });

    test('reads_every_page_new_old_new_across_pages', () async {
      final fake = platform.FakePhotoLibraryPlatform([
        platform.photo('n1', 'n1.jpg', takenAt: DateTime.utc(2026, 4, 1)),
        platform.photo('o1', 'o1.jpg', takenAt: DateTime.utc(2026, 1, 1)),
        platform.photo('n2', 'n2.jpg', takenAt: DateTime.utc(2026, 3, 15)),
        platform.photo('o2', 'o2.jpg', takenAt: DateTime.utc(2025, 6, 1)),
        platform.photo('o3', 'o3.jpg', takenAt: DateTime.utc(2025, 5, 1)),
        platform.photo('n3', 'n3.jpg', takenAt: DateTime.utc(2026, 3, 11)),
        platform.photo('o4', 'o4.jpg', takenAt: DateTime.utc(2024, 1, 1)),
      ]);
      final source = SinceLibrarySource(
        PhotoManagerLibrarySource(fake, pageSize: 2),
        _since,
      );

      expect(await _ids(source), ['n1', 'n2', 'n3']);
      expect(
        fake.calls.where((c) => c.startsWith('page:')),
        ['page:0:2', 'page:1:2', 'page:2:2', 'page:3:2'],
        reason:
            'every page to the short last one; none skipped for an older asset',
      );
    });

    test(
      'an_asset_without_a_taken_time_is_dated_by_its_modified_time',
      () async {
        final source = SinceLibrarySource(
          FakeLibrarySource([
            _asset('modified-after', modified: DateTime.utc(2026, 3, 12)),
            _asset('modified-before', modified: DateTime.utc(2026, 3, 9)),
          ]),
          _since,
        );

        expect(await _ids(source), ['modified-after']);
      },
    );

    test(
      'an_edit_does_not_bring_an_old_photo_in_or_push_a_new_one_out',
      () async {
        final source = SinceLibrarySource(
          FakeLibrarySource([
            _asset(
              'old-edited-now',
              taken: DateTime.utc(2025, 1, 1),
              modified: DateTime.utc(2026, 6, 1),
            ),
            _asset(
              'new-modified-long-ago',
              taken: DateTime.utc(2026, 3, 20),
              modified: DateTime.utc(2020, 1, 1),
            ),
          ]),
          _since,
        );

        expect(await _ids(source), ['new-modified-long-ago']);
      },
    );

    test('no_start_day_is_all_time_and_changes_nothing', () async {
      final all = [
        _asset('a', taken: DateTime.utc(1999, 1, 1)),
        _asset('b', modified: DateTime.utc(2030, 1, 1)),
      ];
      final source = SinceLibrarySource(FakeLibrarySource(all), null);

      expect(await _ids(source), ['a', 'b']);
      expect(await source.assets().toList(), all, reason: 'the same assets');
    });

    test(
      'access_and_content_pass_through_and_dropped_ones_are_not_asked_for',
      () async {
        final inner = FakeLibrarySource([
          _asset('old', taken: DateTime.utc(2020, 1, 1)),
        ], level: LibraryAccess.limited);
        final source = SinceLibrarySource(inner, _since);

        expect(await source.access(), LibraryAccess.limited);
        expect(await _ids(source), isEmpty);
        expect(inner.opens, 0);
        await source.open('x', 'photo').toList();
        expect(inner.opens, 1);
      },
    );
  });
}
