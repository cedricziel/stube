// The library source a real phone gets, over its method channels mocked at the
// binary messenger: what it lists, it must be able to read.

import 'dart:convert';
import 'dart:io';

import 'package:drift/drift.dart' hide isNull;
import 'package:drift/native.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photo_manager/photo_manager.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_stage.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/continued_folder.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/backup/icloud_download.dart';
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/photo_kit_content.dart';

const _plugin = MethodChannel('com.fluttercandies/photo_manager');
const _mediaStore = MethodChannel('dev.stube.photos/media_store');
const _folder = 'stube:files:folder:00000000-0000-7000-8000-000000000002';

List<int> _bytes(String text) => text.codeUnits;

/// One item of the fake PhotoKit: its names and the bytes of each resource.
final class _Item {
  _Item(this.id, this.name, {this.video = false, this.live = false});

  final String id;
  final String name;
  final bool video;
  final bool live;

  int modified = 1772409600;

  /// The untouched resources.
  String original = 'original';
  String motion = 'motion';

  /// Edited, with no rendered version to copy.
  bool noRender = false;

  /// What PhotoKit calls the untouched resource.
  String? originalName;

  /// The rendered edit, when there is one, and its file name.
  String? edit;
  String editName = 'FullSizeRender.jpg';
}

final kitCalls = <String>[];
var exportFails = false;
Object? exportError;
var noFile = false;
final exportCalls = <String>[];
var unrendered = false;
var exportProgress = 0;

/// PhotoKit as the plugin serves it, over the same items as the channel.
final class _Kit implements PhotoKit {
  _Kit(this._library, this._export);

  final List<_Item> Function() _library;
  final File Function(String name, String content) _export;

  _Item _item(AssetEntity entity) =>
      _library().singleWhere((i) => i.id == entity.id);

  @override
  Future<bool> isEdited(AssetEntity entity) async => _item(entity).edit != null;

  @override
  Future<File?> originalFile(
    AssetEntity entity, {
    void Function(double fraction)? onProgress,
  }) async {
    exportCalls.add('original');
    for (var i = 0; i < exportProgress; i++) {
      await Future<void>.delayed(Duration.zero);
      onProgress?.call((i + 1) / exportProgress);
    }
    if (exportError != null) throw exportError!;
    if (exportFails) throw PlatformException(code: 'iCloud');
    if (noFile) return null;
    final item = _item(entity);
    return _export(item.name, item.original);
  }

  @override
  Future<File?> currentFile(
    AssetEntity entity, {
    required bool pairedVideo,
    void Function(double fraction)? onProgress,
  }) async {
    exportCalls.add('current');
    if (exportError != null) throw exportError!;
    if (exportFails) throw PlatformException(code: 'iCloud');
    final item = _item(entity);
    if (pairedVideo) {
      return item.edit == null
          ? _export('IMG_1.MOV', item.motion)
          : _export('FullSizeRender.mov', '${item.motion} ${item.edit}');
    }
    if (item.edit == null) return _export(item.name, 'image manager');
    // What the plugin does when the rendered file cannot be written: it goes on to the
    // untouched one.
    if (unrendered || item.noRender) return _export(item.name, item.original);
    return _export(item.editName, item.edit!);
  }

  @override
  Future<String> currentName(
    AssetEntity entity, {
    required bool pairedVideo,
  }) async {
    final item = _item(entity);
    if (item.noRender) return 'Adjustments.plist';
    return pairedVideo ? 'FullSizeRender.mov' : item.editName;
  }

  @override
  Future<String> originalName(AssetEntity entity) async {
    final item = _item(entity);
    return item.originalName ?? item.name;
  }

  @override
  Future<void> clearExports() async => kitCalls.add('clear');
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  late Directory exports;
  late List<_Item> library;

  File export(String name, String content) =>
      File('${exports.path}/asset_1772409600_o_$name')
        ..writeAsBytesSync(_bytes(content));

  setUp(() {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    exports = Directory.systemTemp.createTempSync('photokit');
    library = [];
    kitCalls.clear();
    exportFails = false;
    exportError = null;
    noFile = false;
    exportCalls.clear();
    unrendered = false;
    exportProgress = 0;
    messenger.setMockMethodCallHandler(_plugin, (call) async {
      final arguments = call.arguments is Map
          ? call.arguments as Map
          : const <Object?, Object?>{};
      _Item item() => library.singleWhere((i) => i.id == arguments['id']);
      Map<String, Object?> entity(_Item i) => {
        'id': i.id,
        'type': i.video ? 2 : 1,
        'subtype': i.live ? 8 : 0,
        'width': 4,
        'height': 3,
        'duration': 0,
        'title': i.name,
        'createDt': 1772323200,
        'modifiedDt': i.modified,
      };
      switch (call.method) {
        case 'getPermissionState':
          return 3; // authorized
        case 'getAssetPathList':
          return {
            'data': [
              {'id': 'all', 'name': 'Recent', 'isAll': true, 'albumType': 1},
            ],
          };
        case 'getAssetListPaged':
          return {
            'data': arguments['page'] == 0
                ? library.map(entity).toList()
                : <Object?>[],
          };
        case 'fetchEntityProperties':
          return entity(item());
      }
      return null;
    });
  });

  tearDown(() {
    debugDefaultTargetPlatformOverride = null;
    messenger.setMockMethodCallHandler(_plugin, null);
    exports.deleteSync(recursive: true);
  });

  LibrarySource source() =>
      deviceLibrarySource(kit: _Kit(() => library, export));

  Future<List<LibraryAsset>> listed() => source().assets().toList();

  Future<String> read(String id, String resource) async => String.fromCharCodes(
    (await source().open(id, resource).toList()).expand((c) => c),
  );

  test(
    'on_an_iphone_the_originals_of_photo_video_and_live_photo_are_read',
    () async {
      library = [
        _Item('A/L0/001', 'IMG_1.HEIC', live: true),
        _Item('B/L0/001', 'IMG_2.MOV', video: true)..original = 'film',
      ];

      final assets = await listed();

      expect(assets.map((a) => resourcesOf(a).map((r) => r.fileName)), [
        ['IMG_1.HEIC', 'IMG_1.MOV'],
        ['IMG_2.MOV'],
      ]);
      expect(await read('A/L0/001', 'photo'), 'original');
      expect(await read('A/L0/001', 'paired_video'), 'motion');
      expect(await read('B/L0/001', 'video'), 'film');
      expect(exports.listSync(), isEmpty, reason: 'no temporary copy stays');
    },
  );

  test(
    'an_edited_item_is_read_as_its_current_rendition_and_named_after_it',
    () async {
      library = [_Item('A/L0/001', 'IMG_1.HEIC', live: true)..edit = 'cropped'];

      final asset = (await listed()).single;

      expect(resourcesOf(asset).map((r) => r.fileName), [
        'IMG_1.jpg',
        'IMG_1.MOV',
      ]);
      expect(await read('A/L0/001', 'photo'), 'cropped');
      expect(await read('A/L0/001', 'paired_video'), 'motion cropped');
      expect(exports.listSync(), isEmpty);
    },
  );

  test('an_edit_is_never_replaced_by_the_untouched_file', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')..edit = 'cropped'];
    unrendered = true;

    await expectLater(
      read('A/L0/001', 'photo'),
      throwsA(isA<LibraryOriginalUnavailable>()),
    );
    expect(exports.listSync(), isEmpty);
  });

  test(
    'an_item_that_cannot_be_fetched_waits_and_leaves_no_partial_export',
    () async {
      library = [_Item('A/L0/001', 'IMG_1.HEIC')];
      exportFails = true;

      await expectLater(
        read('A/L0/001', 'photo'),
        throwsA(isA<LibraryOriginalUnavailable>()),
      );
      expect(kitCalls.last, 'clear');
    },
  );

  test('a_cancelled_read_deletes_its_temporary_copy', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')..original = 'x' * 200000];

    await source().open('A/L0/001', 'photo').first;

    expect(exports.listSync(), isEmpty);
  });

  test('download_progress_comes_through_as_empty_chunks', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')];
    exportProgress = 3;

    final chunks = await source().open('A/L0/001', 'photo').toList();

    expect(chunks.take(3), everyElement(isEmpty));
    expect(utf8.decode(chunks.expand((c) => c).toList()), 'original');
    expect(exports.listSync(), isEmpty);
  });

  test('the_other_route_asks_the_image_manager', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')];

    final bytes = await PhotoKitContent(kit: _Kit(() => library, export))
        .open('A/L0/001', '${otherRouteResource}photo')
        .expand((chunk) => chunk)
        .toList();

    expect(utf8.decode(bytes), 'image manager');
    expect(exportCalls, ['current']);
    expect(exports.listSync(), isEmpty);
  });

  test('a_download_says_how_far_the_item_is_and_stops_saying_it', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')];
    exportProgress = 2;
    final seen = <ICloudDownload?>[];
    void note() => seen.add(iCloudDownload.value);
    iCloudDownload.addListener(note);
    addTearDown(() => iCloudDownload.removeListener(note));

    await PhotoKitContent(kit: _Kit(() => library, export))
        .open(library.first.id, 'photo')
        .drain<void>();

    expect(seen, [
      (localId: library.first.id, fraction: 0.5),
      (localId: library.first.id, fraction: 1.0),
      null,
    ]);
  });

  test('a_read_given_up_while_downloading_deletes_the_late_file', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')];
    exportProgress = 3;

    await source().open('A/L0/001', 'photo').first;
    await Future<void>.delayed(const Duration(milliseconds: 100));

    expect(exports.listSync(), isEmpty);
  });

  test(
    'an_edit_after_the_backup_is_staged_once_under_the_dated_name',
    () async {
      final item = _Item('A/L0/001', 'IMG_1.HEIC');
      library = [item];
      final ledger = await BackupLedger.open(
        NativeDatabase.memory(),
        const AccountScope(server: 'https://home.example', account: 'ada'),
      );
      final staging = Directory.systemTemp.createTempSync('stage_ios');
      addTearDown(() async {
        await ledger.close();
        staging.deleteSync(recursive: true);
      });
      await ledger.registerDevice(
        id: 'dev-1',
        owner: const AccountScope(
          server: 'https://home.example',
          account: 'ada',
        ),
        household: 'h1',
        name: 'iPhone',
        createdAt: DateTime.utc(2026, 3, 1),
      );
      final names = <String>[];
      Future<void> pass() => stageBackup(
        source: source(),
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: () async => 1 << 40,
        onStaged: (staged) async {
          names.add(staged.uploadName);
          await staged.staged.discard();
        },
      );
      const key = AssetKey(
        deviceId: 'dev-1',
        localId: 'A/L0/001',
        resource: 'photo',
      );
      Future<void> linked() async {
        await ledger.markLinking(key);
        await ledger.markDone(
          key,
          fileId: 'stube:files:file:1',
          fileName: 'IMG_1.HEIC',
        );
      }

      await pass();
      expect(names, ['IMG_1.HEIC']);
      await linked();

      item
        ..edit = 'cropped'
        ..modified += 86400;
      await pass();
      await pass();

      expect(names, hasLength(2));
      expect(names.last, matches(r'^IMG_1 \(edited \d{4}-\d{2}-\d{2}\)\.jpg$'));
    },
  );

  group('a person who has given up on an item', () {
    late Directory staging;
    late BackupLedger ledger;
    late _Item item;
    final sent = <String>[];
    const key = AssetKey(
      deviceId: 'dev-1',
      localId: 'A/L0/001',
      resource: 'photo',
    );

    Future<void> pass() => stageBackup(
      source: source(),
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 1 << 40,
      onStaged: (staged) async {
        sent.add(await staged.staged.file.readAsString());
        await staged.staged.discard();
      },
    );

    Future<AssetRow> row() async => (await ledger.asset(key))!;

    setUp(() async {
      sent.clear();
      // Edited, and the edited version is never handed out.
      item = _Item('A/L0/001', 'IMG_1.HEIC')..edit = 'cropped';
      unrendered = true;
      library = [item];
      staging = Directory.systemTemp.createTempSync('staging');
      addTearDown(() => staging.deleteSync(recursive: true));
      const scope = AccountScope(
        server: 'https://home.example',
        account: 'ada',
      );
      ledger = await BackupLedger.open(NativeDatabase.memory(), scope);
      addTearDown(ledger.close);
      await ledger.registerDevice(
        id: 'dev-1',
        owner: scope,
        household: 'h1',
        name: 'iPhone',
        createdAt: DateTime.utc(2026, 3, 1),
      );
    });

    test('each_pass_that_cannot_read_it_is_counted', () async {
      await pass();
      await pass();
      await pass();

      expect((await row()).attempts, BackupLedger.maxAttempts);
      expect((await row()).status, 'hashing');
    });

    test('its_original_is_sent_when_they_ask_for_it', () async {
      await pass();
      await ledger.chooseOriginal(key);
      await pass();

      expect(sent, ['original']);
      expect((await row()).originalOnly, isTrue);
      expect((await row()).attempts, 0);
    });

    test('left_out_it_is_not_tried_until_taken_back', () async {
      await pass();
      await ledger.leaveOut('dev-1', 'A/L0/001');
      exportCalls.clear();
      await pass();

      expect(exportCalls, isEmpty);
      expect((await row()).status, 'skipped');

      await ledger.takeBack('dev-1', 'A/L0/001');
      expect((await row()).status, 'pending');
      expect((await row()).attempts, 0);
    });

    test('a_change_of_its_date_does_not_take_it_back', () async {
      await pass();
      await ledger.leaveOut('dev-1', 'A/L0/001');
      item.modified += 60;
      await pass();

      expect((await row()).status, 'skipped');
    });

    Future<void> wholePass({DateTime? at, bool asked = false}) => stageBackup(
      source: source(),
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 1 << 40,
      covers: (_) => true,
      retrySharedNow: asked,
      clock: () => at ?? DateTime.now(),
      onStaged: (staged) async => staged.staged.discard(),
    );

    test('one_left_out_that_leaves_the_library_is_not_listed', () async {
      Future<(int, int)> listed() async {
        final status = await ledger.readStatus(
          'dev-1',
          listLimit: 5,
          includeVideos: true,
        );
        return (status.leftOutByPerson, status.notBackedUp);
      }

      await pass();
      await ledger.leaveOut('dev-1', 'A/L0/001');

      library = [];
      await wholePass();
      expect(await listed(), (0, 0));

      // Back again, as when its album is ticked again: the choice stands.
      library = [item];
      exportCalls.clear();
      await wholePass();
      expect(await listed(), (1, 1));
      expect(exportCalls, isEmpty);
    });

    test('a_chosen_original_that_cannot_be_read_says_why', () async {
      await pass();
      await ledger.chooseOriginal(key);
      exportFails = true;
      addTearDown(() => exportFails = false);
      exportCalls.clear();
      for (var i = 0; i < BackupLedger.maxAttempts; i++) {
        await pass();
      }

      expect(exportCalls, ['original', 'original', 'original']);
      expect((await row()).lastProblem, contains('original-unavailable'));
      expect((await row()).attempts, BackupLedger.maxAttempts);
    });

    test('an_edit_that_never_arrives_is_tried_once_a_day', () async {
      await pass();
      await ledger.chooseOriginal(key);
      await pass();
      await ledger.markLinking(key);
      await ledger.markDone(
        key,
        fileId: 'stube:files:file:1',
        fileName: 'IMG_1.HEIC',
      );
      final day = DateTime(2026, 4, 1, 12);
      Future<int> tries(DateTime at, {bool asked = false}) async {
        exportCalls.clear();
        await wholePass(at: at, asked: asked);
        return exportCalls.length;
      }

      expect(await tries(day), 1);
      expect(await tries(day.add(const Duration(hours: 23))), 0);
      expect(await tries(day.add(const Duration(hours: 1)), asked: true), 1);
      expect(await tries(day.add(const Duration(hours: 26))), 1);
    });
  });

  group('an edited item with no rendered version', () {
    late Directory staging;
    late BackupLedger ledger;
    late _Item item;
    final names = <String>[];
    final sent = <String>[];
    const key = AssetKey(
      deviceId: 'dev-1',
      localId: 'A/L0/001',
      resource: 'photo',
    );

    Future<BackupLedger> freshLedger() async {
      final opened = await BackupLedger.open(
        NativeDatabase.memory(),
        const AccountScope(server: 'https://home.example', account: 'ada'),
      );
      addTearDown(opened.close);
      await opened.registerDevice(
        id: 'dev-1',
        owner: const AccountScope(
          server: 'https://home.example',
          account: 'ada',
        ),
        household: 'h1',
        name: 'iPhone',
        createdAt: DateTime.utc(2026, 3, 1),
      );
      return opened;
    }

    Future<void> pass({ContinuedFolder? continued}) => stageBackup(
      source: source(),
      ledger: ledger,
      deviceId: 'dev-1',
      directory: staging,
      freeBytes: () async => 1 << 40,
      continued: continued,
      onStaged: (staged) async {
        names.add(staged.uploadName);
        sent.add(await staged.staged.file.readAsString());
        await staged.staged.discard();
      },
    );

    Future<void> linked() async {
      await ledger.markLinking(key);
      await ledger.markDone(
        key,
        fileId: 'stube:files:file:1',
        fileName: 'IMG_1.HEIC',
      );
    }

    Future<AssetRow> row() async => (await ledger.asset(key))!;

    setUp(() async {
      names.clear();
      sent.clear();
      item = _Item('A/L0/001', 'IMG_1.HEIC')
        ..edit = 'cropped'
        ..noRender = true;
      library = [item];
      staging = Directory.systemTemp.createTempSync('staging');
      addTearDown(() => staging.deleteSync(recursive: true));
      ledger = await freshLedger();
    });

    test('its_original_is_backed_up_and_marked_without_the_edit', () async {
      await pass();
      await linked();

      expect(names, ['IMG_1.HEIC']);
      expect(sent, ['original']);
      expect((await row()).originalOnly, isTrue);
    });

    test('it_is_never_exported_to_be_rejected', () async {
      await pass();
      await linked();
      expect(exportCalls, ['original']);
      exportCalls.clear();

      await pass();

      expect(exportCalls, isEmpty);
    });

    test('one_that_left_the_library_is_no_longer_listed', () async {
      await pass();
      await linked();
      Future<int> listedWithoutEdit() async => (await ledger.readStatus(
        'dev-1',
        listLimit: 5,
        includeVideos: true,
      )).withoutEdit;
      Future<void> wholePass() => stageBackup(
        source: source(),
        ledger: ledger,
        deviceId: 'dev-1',
        directory: staging,
        freeBytes: () async => 1 << 40,
        covers: (_) => true,
        onStaged: (staged) async => staged.staged.discard(),
      );
      await wholePass();
      expect(await listedWithoutEdit(), 1);

      library = [];
      await wholePass();
      expect(await listedWithoutEdit(), 0);

      // Back again, as when its album is ticked again.
      library = [item];
      await wholePass();
      expect(await listedWithoutEdit(), 1);
    });

    test('a_render_that_was_not_fetched_sends_nothing', () async {
      item.noRender = false;
      unrendered = true;

      await pass();

      expect(names, isEmpty);
      expect((await row()).lastProblem, 'original-edit');
    });

    test('an_original_of_no_known_name_is_not_sent', () async {
      item.originalName = '';

      await pass();

      expect(names, isEmpty);
    });

    test('a_later_run_tries_again_and_sends_nothing', () async {
      await pass();
      await linked();

      await pass();
      exportError = PlatformException(code: 'PHPhotosErrorDomain (3169)');
      await pass();

      expect(names, hasLength(1));
      expect((await row()).status, 'done');
      expect((await row()).originalOnly, isTrue);
      expect((await row()).lastProblem, isNull);
    });

    test('the_edit_goes_up_once_it_can_be_read', () async {
      await pass();
      await linked();

      item.noRender = false;
      await pass();
      await linked();
      await pass();

      expect(names, hasLength(2));
      expect(names.last, matches(r'^IMG_1 \(edited \d{4}-\d{2}-\d{2}\)'));
      expect(sent.last, 'cropped');
      expect((await row()).originalOnly, isFalse);
    });

    test('after_a_reinstall_the_original_is_not_sent_again', () async {
      await pass();
      final hash = (await row()).blake3!;
      ledger = await freshLedger();
      await ledger.bindRootFolder('dev-1', _folder);
      names.clear();

      await pass(
        continued: ContinuedFolder(
          folderId: _folder,
          knownFile: (asked) async => asked == hash
              ? KnownFile(
                  fileId:
                      'stube:files:file:00000000-0000-7000-8000-000000000001',
                  name: 'IMG_1.HEIC',
                )
              : null,
        ),
      );

      expect(names, isEmpty);
      expect((await row()).status, 'done');
      expect((await row()).originalOnly, isTrue);
    });

    test('an_original_is_never_sent_as_a_new_edit', () async {
      item.noRender = false;
      await pass();
      await linked();

      item
        ..noRender = true
        ..modified += 86400;
      await pass();

      expect(names, hasLength(1));
      expect((await row()).lastProblem, 'original-edit');
    });
  });

  test('on_android_every_listed_item_can_be_read', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    library = [_Item('7', 'IMG_7.JPG')];
    var sent = false;
    messenger.setMockMethodCallHandler(_mediaStore, (call) async {
      switch (call.method) {
        case 'volumes':
          return [
            {'name': 'external_primary', 'version': 'v1'},
          ];
        case 'page':
          return {
            'rows': [
              {
                'id': 7,
                'video': false,
                'name': 'IMG_7.JPG',
                'size': 8,
                'added': 1772323200,
                'modified': 1772409600,
                'taken': 1772323200000,
              },
            ],
          };
        case 'open':
          return {'handle': 1};
        case 'read':
          final chunk = sent ? <int>[] : _bytes('original');
          sent = true;
          return {'bytes': Uint8List.fromList(chunk)};
      }
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(_mediaStore, null));

    final asset = (await listed()).single;

    expect(asset.localId, 'a1:external_primary:v1:7');
    expect(await read(asset.localId, 'photo'), 'original');
  });

  for (final (name, thrown, problem) in <(String, Object, String)>[
    (
      'no_network',
      PlatformException(code: 'PHPhotosErrorDomain (3169)'),
      'original-offline',
    ),
    (
      'a_lost_connection',
      PlatformException(code: 'NSURLErrorDomain (-1009)'),
      'original-offline',
    ),
    (
      'no_space_left',
      PlatformException(code: 'PHPhotosErrorDomain (3305)'),
      'original-phone-full',
    ),
    (
      'a_full_disk',
      const FileSystemException('write', 'x', OSError('full', 28)),
      'original-phone-full',
    ),
    (
      'an_icloud_failure',
      PlatformException(code: 'CloudPhotoLibraryErrorDomain (81)'),
      'original-icloud:CloudPhotoLibraryErrorDomain.81',
    ),
    (
      'any_other_system_error',
      PlatformException(code: 'PHPhotosErrorDomain (3302)'),
      'original-unavailable:PHPhotosErrorDomain.3302',
    ),
    (
      'an_error_without_a_code',
      PlatformException(code: 'IMG_1.MOV could not be read'),
      'original-unavailable:other',
    ),
    (
      'a_url_error_that_says_nothing_of_the_network',
      PlatformException(code: 'NSURLErrorDomain (-1200)'),
      'original-unavailable:NSURLErrorDomain.-1200',
    ),
  ]) {
    test('why_an_item_could_not_be_read_is_kept_for_$name', () async {
      library = [_Item('A/L0/001', 'IMG_1.HEIC')];
      exportError = thrown;

      await expectLater(
        read('A/L0/001', 'photo'),
        throwsA(
          isA<LibraryOriginalUnavailable>().having(
            (e) => e.problem,
            'problem',
            problem,
          ),
        ),
      );
    });
  }

  for (final code in [-1009, -1001, -1003, -1004, -1005, -1006, -1018, -1020]) {
    test('url_error_${-code}_is_a_missing_connection', () async {
      library = [_Item('A/L0/001', 'IMG_1.HEIC')];
      exportError = PlatformException(code: 'NSURLErrorDomain ($code)');

      await expectLater(
        read('A/L0/001', 'photo'),
        throwsA(
          isA<LibraryOriginalUnavailable>().having(
            (e) => e.problem,
            'problem',
            'original-offline',
          ),
        ),
      );
    });
  }

  test('no_file_and_no_error_is_told_apart', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')];
    noFile = true;

    await expectLater(
      read('A/L0/001', 'photo'),
      throwsA(
        isA<LibraryOriginalUnavailable>().having(
          (e) => e.problem,
          'problem',
          'original-unavailable:no-file',
        ),
      ),
    );
  });

  test('an_edit_the_phone_does_not_hand_out_says_so', () async {
    library = [_Item('A/L0/001', 'IMG_1.HEIC')..edit = 'edited'];
    unrendered = true;

    await expectLater(
      read('A/L0/001', 'photo'),
      throwsA(
        isA<LibraryOriginalUnavailable>().having(
          (e) => e.problem,
          'problem',
          'original-edit',
        ),
      ),
    );
  });
}
