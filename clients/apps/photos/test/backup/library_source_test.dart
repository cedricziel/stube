import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';

LibraryAsset _photo({String? paired, String? alternate}) => LibraryAsset(
  localId: 'A/L0/001',
  kind: LibraryKind.photo,
  originalName: 'IMG_1234.HEIC',
  modifiedAt: DateTime.utc(2026, 3, 1),
  pairedVideoName: paired,
  alternateName: alternate,
);

List<(String, String)> _pairs(LibraryAsset a) => [
  for (final r in resourcesOf(a)) (r.resource, r.fileName),
];

void main() {
  test('live_photo_yields_heic_and_mov', () {
    final live = _photo(paired: 'IMG_1234.MOV');
    expect(live.isLivePhoto, isTrue);
    expect(_pairs(live), [
      ('photo', 'IMG_1234.HEIC'),
      ('paired_video', 'IMG_1234.MOV'),
    ]);
  });

  test('raw_plus_jpeg_yields_photo_and_alternate', () {
    final pair = LibraryAsset(
      localId: 'B',
      kind: LibraryKind.photo,
      originalName: 'DSC_0001.JPG',
      alternateName: 'DSC_0001.DNG',
      modifiedAt: DateTime.utc(2026, 3, 1),
    );
    expect(_pairs(pair), [
      ('photo', 'DSC_0001.JPG'),
      ('alternate', 'DSC_0001.DNG'),
    ]);
  });

  test('a_plain_photo_and_a_video_yield_one_resource_each', () {
    expect(_pairs(_photo()), [('photo', 'IMG_1234.HEIC')]);
    final video = LibraryAsset(
      localId: 'V',
      kind: LibraryKind.video,
      originalName: 'MOV_9.MP4',
      modifiedAt: DateTime.utc(2026, 3, 1),
    );
    expect(_pairs(video), [('video', 'MOV_9.MP4')]);
    expect(
      () => LibraryAsset(
        localId: 'V',
        kind: LibraryKind.video,
        originalName: 'MOV_9.MP4',
        alternateName: 'x.DNG',
        modifiedAt: DateTime.utc(2026, 3, 1),
      ),
      throwsArgumentError,
    );
  });

  test('edited_name_uses_the_local_date_at_edit_time', () {
    final edited = DateTime.utc(2026, 12, 13, 23, 30);
    expect(
      editedName('IMG_1234.HEIC', edited, utcOffset: Duration.zero),
      'IMG_1234 (edited 2026-12-13).HEIC',
    );
    expect(
      editedName('IMG_1234.HEIC', edited, utcOffset: const Duration(hours: 2)),
      'IMG_1234 (edited 2026-12-14).HEIC',
    );
    expect(
      editedName('IMG_1234.HEIC', edited, utcOffset: const Duration(hours: -5)),
      'IMG_1234 (edited 2026-12-13).HEIC',
    );
    // A date that rolls back across a month boundary.
    expect(
      editedName(
        'a.jpg',
        DateTime.utc(2026, 3, 1, 1),
        utcOffset: const Duration(hours: -2),
      ),
      'a (edited 2026-02-28).jpg',
    );
    // No extension, multiple dots, a leading dot.
    expect(
      editedName('IMG_1234', edited, utcOffset: Duration.zero),
      'IMG_1234 (edited 2026-12-13)',
    );
    expect(
      editedName('trip.2026.final.jpeg', edited, utcOffset: Duration.zero),
      'trip.2026.final (edited 2026-12-13).jpeg',
    );
    expect(
      editedName('.hidden', edited, utcOffset: Duration.zero),
      '.hidden (edited 2026-12-13)',
    );
    // A non-UTC input is read as the same instant.
    expect(
      editedName(
        'a.jpg',
        DateTime.parse('2026-12-14T01:30:00+02:00'),
        utcOffset: Duration.zero,
      ),
      'a (edited 2026-12-13).jpg',
    );
  });

  test('edited_name_handles_fractional_offsets', () {
    // The instant just before and exactly at local midnight of 2026-12-14.
    final cases = <(Duration, DateTime)>[
      (
        const Duration(hours: 5, minutes: 30),
        DateTime.utc(2026, 12, 13, 18, 30),
      ),
      (
        const Duration(hours: 5, minutes: 45),
        DateTime.utc(2026, 12, 13, 18, 15),
      ),
      (
        const Duration(hours: -3, minutes: -30),
        DateTime.utc(2026, 12, 14, 3, 30),
      ),
      (
        const Duration(hours: -9, minutes: -30),
        DateTime.utc(2026, 12, 14, 9, 30),
      ),
    ];
    for (final (offset, midnight) in cases) {
      expect(
        editedName('a.jpg', midnight, utcOffset: offset),
        'a (edited 2026-12-14).jpg',
        reason: '$offset at midnight',
      );
      expect(
        editedName(
          'a.jpg',
          midnight.subtract(const Duration(minutes: 1)),
          utcOffset: offset,
        ),
        'a (edited 2026-12-13).jpg',
        reason: '$offset a minute before',
      );
    }
  });

  test('edited_name_keeps_the_original_stem_and_the_rendition_extension', () {
    final edited = LibraryAsset(
      localId: 'A',
      kind: LibraryKind.photo,
      originalName: 'IMG_1234.HEIC',
      renditionName: 'FullSizeRender.jpg',
      modifiedAt: DateTime.utc(2026, 12, 13, 23, 30),
    );
    expect(_pairs(edited), [('photo', 'IMG_1234.jpg')]);
    expect(
      editedName(
        resourcesOf(edited).single.fileName,
        edited.modifiedAt,
        utcOffset: const Duration(hours: 2),
      ),
      'IMG_1234 (edited 2026-12-14).jpg',
    );
    // A rendition without an extension leaves the original's.
    final bare = LibraryAsset(
      localId: 'B',
      kind: LibraryKind.photo,
      originalName: 'IMG_1.HEIC',
      renditionName: 'render',
      modifiedAt: DateTime.utc(2026, 3, 1),
    );
    expect(_pairs(bare), [('photo', 'IMG_1.HEIC')]);
  });
}
