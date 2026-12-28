// The cheap question the real library source answers before a whole read: did anything change?

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/photo_library_platform.dart';
import 'package:photos/backup/photo_manager_library_source.dart';

import 'support/fake_photo_library_platform.dart';

final class _Stamping
    implements StampingPhotoLibraryPlatform, AlbumPhotoLibraryPlatform {
  final _fake = FakePhotoLibraryPlatform(const []);
  var newest = '2:b:100';
  var holidays = 1;

  List<String> get calls => _fake.calls;
  set state(PlatformPermission value) => _fake.state = value;

  @override
  Future<String> newestChange() async => newest;

  @override
  Future<List<LibraryAlbum>> albums() async => [
    LibraryAlbum(id: 'holidays', name: 'Holidays', count: holidays),
    const LibraryAlbum(id: 'other', name: 'Other', count: 9),
  ];

  @override
  Future<Set<String>> assetsInAlbums(
    Set<String> albumIds, {
    required int size,
  }) async => const {};

  @override
  Future<PlatformPermission> permission() => _fake.permission();

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) => _fake.assetPage(page: page, size: size);
}

void main() {
  late _Stamping platform;
  late PhotoManagerLibrarySource source;

  setUp(() {
    platform = _Stamping();
    source = PhotoManagerLibrarySource(platform);
  });

  test('it changes with the library and reads no page of it', () async {
    final before = await source.changeStamp(const {});
    platform.newest = '3:c:101';

    expect(await source.changeStamp(const {}), isNot(before));
    expect(platform.calls.where((call) => call.startsWith('page')), isEmpty);
  });

  test('it follows the picked albums only', () async {
    final picked = await source.changeStamp({'holidays'});
    final all = await source.changeStamp(const {});
    platform.holidays = 2;

    expect(await source.changeStamp({'holidays'}), isNot(picked));
    expect(await source.changeStamp(const {}), all);
  });

  test('a library that may not be read has none', () async {
    platform.state = PlatformPermission.denied;

    expect(await source.changeStamp(const {}), isNull);
  });
}
