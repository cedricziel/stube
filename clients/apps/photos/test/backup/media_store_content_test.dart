// Opening a backup resource on Android: through its own volume's content, only
// while the identity is current, with the original bytes untouched, and with
// every handle closed however the read ends.

import 'dart:typed_data';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_identity.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_bridge.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'support/fake_media_store.dart';
import 'support/fake_photo_library_platform.dart';

const primary = MediaStoreVolume(name: 'external_primary', version: '1337');
const card = MediaStoreVolume(name: '0A1B-2C3D', version: '77');

String idOf(MediaStoreVolume v, int id) => AndroidMediaIdentity(
  volume: v.name,
  version: v.version,
  mediaId: '$id',
).canonical;

Future<Uint8List> bytesOf(Stream<List<int>> stream) async {
  final out = BytesBuilder(copy: false);
  await for (final chunk in stream) {
    out.add(chunk);
  }
  return out.takeBytes();
}

void main() {
  late FakeMediaStore store;
  late MediaStoreContent content;
  // Every byte value, so any text decoding or trimming would show.
  final original = Uint8List.fromList([for (var i = 0; i < 1000; i++) i % 256]);

  setUp(() {
    store = FakeMediaStore([primary, card], const {})
      ..content['external_primary/42'] = original
      ..content['0A1B-2C3D/42'] = Uint8List.fromList([9, 9, 9]);
    content = MediaStoreContent(store, chunkSize: 300);
  });

  test('a_photo_streams_its_original_bytes_untouched', () async {
    final out = await bytesOf(content.open(idOf(primary, 42), 'photo'));

    expect(out, original);
    expect(store.opens, ['external_primary:1337:42:photo']);
    expect(store.closed, store.opened);
  });

  test('the_same_id_on_another_volume_opens_that_volumes_item', () async {
    final out = await bytesOf(content.open(idOf(card, 42), 'photo'));

    expect(out, [9, 9, 9]);
    expect(store.opens, ['0A1B-2C3D:77:42:photo']);
  });

  test('a_video_is_opened_as_a_video', () async {
    store.content['external_primary/7'] = Uint8List.fromList([1]);

    await bytesOf(content.open(idOf(primary, 7), 'video'));

    expect(store.opens, ['external_primary:1337:7:video']);
  });

  test('a_stale_identity_is_never_opened', () async {
    final stale = AndroidMediaIdentity(
      volume: 'external_primary',
      version: '1',
      mediaId: '42',
    ).canonical;

    await expectLater(
      content.open(stale, 'photo').toList(),
      throwsA(
        isA<LibraryIdentityNotCurrent>().having(
          (e) => e.currency,
          'currency',
          IdentityCurrency.stale,
        ),
      ),
    );
    expect(store.opens, isEmpty);
  });

  test('a_volume_that_is_not_listed_is_unavailable_and_never_opened', () async {
    store.volumeList = [primary];

    await expectLater(
      content.open(idOf(card, 42), 'photo').toList(),
      throwsA(
        isA<LibraryIdentityNotCurrent>().having(
          (e) => e.currency,
          'currency',
          IdentityCurrency.unavailable,
        ),
      ),
    );
    expect(store.opens, isEmpty);
  });

  test('a_volume_that_changes_while_opening_is_refused', () async {
    // Listed as current when checked, changed by the time the bridge opens it.
    final racing = _ChangesOnOpen(store);

    await expectLater(
      MediaStoreContent(racing).open(idOf(primary, 42), 'photo').toList(),
      throwsA(isA<LibraryIdentityNotCurrent>()),
    );
    expect(store.opened, isEmpty);
  });

  test('a_volume_that_changes_mid_read_fails_the_stream_and_closes', () async {
    store.readsBeforeChange = 1;

    await expectLater(
      content.open(idOf(primary, 42), 'photo').toList(),
      throwsA(isA<LibraryIdentityNotCurrent>()),
    );
    expect(store.closed, store.opened);
  });

  test('the_handle_is_closed_when_the_reader_cancels', () async {
    final stream = content.open(idOf(primary, 42), 'photo');

    await stream.first;

    expect(store.opened, hasLength(1));
    expect(store.closed, store.opened);
  });

  test('the_handle_is_closed_when_a_read_fails', () async {
    store.readFailure = StateError('/storage/emulated/0/DCIM/private.jpg');

    await expectLater(
      content.open(idOf(primary, 42), 'photo').toList(),
      throwsA(
        isA<LibraryPlatformFailed>()
            .having((e) => e.causeType, 'causeType', 'StateError')
            .having((e) => '$e', 'text', isNot(contains('private'))),
      ),
    );
    expect(store.closed, store.opened);
  });

  test('an_original_that_cannot_be_guaranteed_fails_closed', () async {
    store.originalUnavailable = true;

    await expectLater(
      content.open(idOf(primary, 42), 'photo').toList(),
      throwsA(isA<LibraryOriginalUnavailable>()),
    );
    expect(store.opened, isEmpty);
  });

  test('resources_android_does_not_have_are_unsupported', () async {
    for (final resource in ['paired_video', 'alternate', 'thumbnail']) {
      await expectLater(
        content.open(idOf(primary, 42), resource).toList(),
        throwsA(isA<LibraryOpenUnsupported>()),
      );
    }
    expect(store.opens, isEmpty);
  });

  test(
    'a_bare_or_malformed_id_is_refused_without_touching_the_store',
    () async {
      for (final id in ['42', 'IOS-LOCAL-ID', 'a1:x:y']) {
        await expectLater(
          content.open(id, 'photo').toList(),
          throwsA(isA<LibraryPlatformFailed>()),
        );
      }
      expect(store.calls, isEmpty);
      expect(store.opens, isEmpty);
    },
  );

  test('a_failed_open_names_nothing', () async {
    store.content.remove('external_primary/42');

    await expectLater(
      content.open(idOf(primary, 42), 'photo').toList(),
      throwsA(
        isA<LibraryPlatformFailed>().having(
          (e) => e.causeType,
          'causeType',
          'StateError',
        ),
      ),
    );
  });

  test(
    'the_library_source_opens_through_the_content_when_it_has_one',
    () async {
      final source = PhotoManagerLibrarySource(
        FakePhotoLibraryPlatform(const []),
        content: content,
      );

      expect(await bytesOf(source.open(idOf(primary, 42), 'photo')), original);
    },
  );

  test('a_source_without_content_still_cannot_open', () {
    final source = PhotoManagerLibrarySource(
      FakePhotoLibraryPlatform(const []),
    );

    expect(
      () => source.open(idOf(primary, 42), 'photo'),
      throwsA(isA<LibraryOpenUnsupported>()),
    );
  });

  test('a_native_failure_keeps_its_type_only', () async {
    final failing = _FailingOpen();

    await expectLater(
      MediaStoreContent(failing).open(idOf(primary, 42), 'photo').toList(),
      throwsA(
        isA<LibraryPlatformFailed>().having(
          (e) => e.causeType,
          'causeType',
          'PlatformException',
        ),
      ),
    );
  });
}

/// Lists the volume as current, then opens it as changed.
final class _ChangesOnOpen extends FakeMediaStore {
  _ChangesOnOpen(FakeMediaStore inner) : super(inner.volumeList, const {});

  @override
  Future<MediaStoreOpen> open({
    required String volume,
    required String version,
    required int mediaId,
    required bool video,
  }) async => const MediaStoreOpenVolumeChanged();
}

final class _FailingOpen extends FakeMediaStore {
  _FailingOpen() : super([primary], const {});

  @override
  Future<MediaStoreOpen> open({
    required String volume,
    required String version,
    required int mediaId,
    required bool video,
  }) async => throw PlatformException(
    code: 'platform',
    message: '/storage/emulated/0/DCIM/private.jpg',
  );
}
