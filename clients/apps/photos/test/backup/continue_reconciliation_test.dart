// Continuing a backup of an existing device folder (mobile-apps 17.2): what the chosen folder
// holds, as a map from the BLAKE3 of the content to the Files id of the file, is matched against
// local resources whose content was hashed, and exactly the matching ones become `done` in the
// explicitly chosen device's ledger without anything being sent. Real ledger, synthetic
// candidates and a confirmed map; nothing here reads a library, a folder or the network.
import 'dart:async';

import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/continue_reconciliation.dart';
import 'package:stube_core/stube_core.dart' show FilesNode;

const _scope = AccountScope(server: 'https://home.example', account: 'alex');
const _folder = 'stube:files:folder:00000000-0000-4000-8000-0000000000f1';
const _other = 'stube:files:folder:00000000-0000-4000-8000-0000000000f2';
final _t0 = DateTime.utc(2026, 3, 1);

String _hash(int n) => n.toRadixString(16).padLeft(64, '0');
String _fileId(int n) =>
    'stube:files:file:00000000-0000-4000-8000-${n.toRadixString(16).padLeft(12, '0')}';

LocalCandidate _candidate(
  String localId,
  String resource,
  int hash, {
  int day = 1,
  int size = 1000,
  String? name,
}) => LocalCandidate(
  localId: localId,
  resource: resource,
  modifiedAt: _t0.add(Duration(days: day)),
  takenAt: _t0.add(Duration(days: day)),
  fileName: name ?? '$localId-$resource.bin',
  blake3: _hash(hash),
  size: size,
);

/// Sees every write to the asset table; with [failFor] set, fails the one that makes that local
/// id `done`, the way a full disk would.
final class _Writes extends QueryInterceptor {
  /// The asset writes so far, statement and arguments.
  final writes = <List<Object?>>[];

  /// The local id whose write to `done` fails, if any.
  String? failFor;

  void _see(String statement, List<Object?> args) {
    if (!statement.contains('"asset"')) return;
    writes.add(args);
    if (failFor != null && args.contains('done') && args.contains(failFor)) {
      throw StateError('disk full /secret/path');
    }
  }

  @override
  Future<int> runInsert(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    _see(statement, args);
    return super.runInsert(executor, statement, args);
  }

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    _see(statement, args);
    return super.runUpdate(executor, statement, args);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late _Writes failing;

  Future<void> device(String id, {String? folder = _folder}) async {
    await ledger.registerDevice(
      id: id,
      owner: _scope,
      household: 'stube:core:household:h',
      name: 'Phone $id',
      createdAt: _t0,
    );
    if (folder != null) expect(await ledger.bindRootFolder(id, folder), isTrue);
  }

  AssetKey key(String localId, String resource, {String device = 'dev-a'}) =>
      AssetKey(deviceId: device, localId: localId, resource: resource);

  Future<AssetRow> row(AssetKey k) async => (await ledger.asset(k))!;

  Future<ContinueReconciliation> reconcile(
    List<LocalCandidate> candidates,
    Map<String, String> files, {
    String device = 'dev-a',
    String folder = _folder,
  }) => reconcileContinuedDevice(
    ledger,
    deviceId: device,
    folderId: folder,
    files: files,
    candidates: candidates,
  );

  Future<void> scan(String localId, String resource, {int day = 1}) =>
      ledger.recordScan('dev-a', [
        ScannedResource(
          localId: localId,
          resource: resource,
          modifiedAt: _t0.add(Duration(days: day)),
        ),
      ]);

  Future<int> assetCount() async => (await ledger.uploadQueue('dev-a')).length;

  setUp(() async {
    failing = _Writes();
    ledger = await BackupLedger.open(
      NativeDatabase.memory().interceptWith(failing),
      _scope,
    );
    await device('dev-a');
  });
  tearDown(() => ledger.close());

  test('continue_marks_matching_hashes_done_without_upload', () async {
    final result = await reconcile(
      [
        _candidate('p1', 'photo', 1, size: 111, name: 'IMG_1.jpg'),
        _candidate('v1', 'video', 2, size: 222, name: 'MOV_1.mp4'),
      ],
      {_hash(1): _fileId(1), _hash(2): _fileId(2)},
    );

    expect(
      (result.marked, result.unmatched, result.kept, result.invalid),
      (2, 0, 0, 0),
    );
    final photo = await row(key('p1', 'photo'));
    expect(photo.status, 'done');
    expect(photo.fileId, _fileId(1));
    expect(photo.fileName, 'IMG_1.jpg');
    expect(photo.blake3, _hash(1));
    expect(photo.size, 111);
    expect(photo.fileBlake3, _hash(1));
    expect(photo.fileSize, 111);
    expect(
      photo.takenAt,
      _t0.add(const Duration(days: 1)).millisecondsSinceEpoch,
    );
    expect((photo.attempts, photo.uploadUrl, photo.idemKey), (0, null, null));
    expect(
      photo.modifiedAt,
      _t0.add(const Duration(days: 1)).millisecondsSinceEpoch,
    );
    expect((await row(key('v1', 'video'))).fileId, _fileId(2));
    expect(await assetCount(), 0, reason: 'nothing waits for an upload');

    // The next scan of the unchanged library leaves them alone; an edit later keeps the link as
    // the evidence of the earlier backup.
    final unchanged = await ledger.recordScan('dev-a', [
      ScannedResource(
        localId: 'p1',
        resource: 'photo',
        modifiedAt: _t0.add(const Duration(days: 1)),
      ),
    ]);
    expect(unchanged.unchanged, 1);
    await ledger.recordScan('dev-a', [
      ScannedResource(
        localId: 'p1',
        resource: 'photo',
        modifiedAt: _t0.add(const Duration(days: 9)),
      ),
    ]);
    final edited = await row(key('p1', 'photo'));
    expect(
      (edited.status, edited.fileId, edited.fileBlake3),
      ('pending', _fileId(1), _hash(1)),
    );
  });

  group('exact matches only', () {
    test(
      'a hash the folder does not hold is skipped and writes nothing',
      () async {
        final result = await reconcile(
          [_candidate('p1', 'photo', 1), _candidate('p2', 'photo', 3)],
          {_hash(1): _fileId(1), _hash(9): _fileId(9)},
        );

        expect((result.marked, result.unmatched), (1, 1));
        expect(await ledger.asset(key('p2', 'photo')), isNull);
      },
    );

    test(
      'a hash that is not a lowercase BLAKE3 hex is invalid, never matched',
      () async {
        final upper = _hash(0xabc).toUpperCase();
        final result = await reconcile(
          [
            LocalCandidate(
              localId: 'p1',
              resource: 'photo',
              modifiedAt: _t0,
              fileName: 'a.jpg',
              blake3: upper,
              size: 1,
            ),
            LocalCandidate(
              localId: 'p2',
              resource: 'photo',
              modifiedAt: _t0,
              fileName: 'b.jpg',
              blake3: 'abc',
              size: 1,
            ),
          ],
          {upper: _fileId(1), 'abc': _fileId(2)},
        );

        expect((result.marked, result.invalid), (0, 2));
        expect(await ledger.asset(key('p1', 'photo')), isNull);
        expect(await ledger.asset(key('p2', 'photo')), isNull);
      },
    );

    test('a file id that is not a Files file id is not believed', () async {
      final result = await reconcile(
        [_candidate('p1', 'photo', 1), _candidate('p2', 'photo', 2)],
        {
          _hash(1): 'stube:files:folder:00000000-0000-4000-8000-000000000001',
          _hash(2): '',
        },
      );

      expect((result.marked, result.invalid), (0, 2));
      expect(await ledger.asset(key('p1', 'photo')), isNull);
    });

    test('a file id of the wrong shape is not believed', () async {
      const uuid = '0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10';
      final shapes = [
        'stube:files:file:${'-' * 36}',
        'stube:files:file:0193a4-f27c1e-7b3a-9f00-4d2c1a7e5b10',
        'stube:files:file:0193a4f27c-1e7-b3a9-f004-d2c1a7e5b10a',
        'stube:files:file:${uuid.toUpperCase()}',
        'stube:files:file:${uuid.replaceAll('-', '')}',
        'stube:files:file:$uuid\n',
        'stube:files:file: $uuid',
        'stube:files:file:$uuid:x',
        'stube:Files:file:$uuid',
        'stube:files:folder:$uuid',
        'urn:files:file:$uuid',
      ];
      final candidates = [
        for (var i = 0; i < shapes.length; i++)
          _candidate('p$i', 'photo', i + 1),
      ];

      final result = await reconcile(candidates, {
        for (var i = 0; i < shapes.length; i++) _hash(i + 1): shapes[i],
      });

      expect((result.marked, result.invalid), (0, shapes.length));
      expect(await assetCount(), 0);
      for (var i = 0; i < shapes.length; i++) {
        expect(
          await ledger.asset(key('p$i', 'photo')),
          isNull,
          reason: shapes[i],
        );
      }
    });

    test('the id Files answers for a file is the shape that is believed', () async {
      // What the client reads off the wire, as `FilesNode`, not a hand-made id.
      final node = FilesNode.parse({
        'id': 'stube:files:file:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10',
        'kind': 'file',
        'name': 'IMG_0001.jpg',
        'blake3': _hash(1),
      }, 'listChildren');

      final result = await reconcile(
        [_candidate('p1', 'photo', 1)],
        {_hash(1): node.id},
      );

      expect((result.marked, result.invalid), (1, 0));
      expect((await row(key('p1', 'photo'))).fileId, node.id);
    });

    test(
      'the same content twice links both resources to the one file',
      () async {
        final result = await reconcile(
          [_candidate('p1', 'photo', 1), _candidate('p2', 'photo', 1)],
          {_hash(1): _fileId(1)},
        );

        expect(result.marked, 2);
        expect((await row(key('p1', 'photo'))).fileId, _fileId(1));
        expect((await row(key('p2', 'photo'))).fileId, _fileId(1));
      },
    );

    test('a second run marks nothing again', () async {
      final candidates = [_candidate('p1', 'photo', 1)];
      await reconcile(candidates, {_hash(1): _fileId(1)});

      final again = await reconcile(candidates, {_hash(1): _fileId(1)});

      expect((again.marked, again.kept), (0, 1));
    });
  });

  group('existing work is preserved', () {
    Future<List<Object?>> snapshot(AssetKey k) async {
      final r = await row(k);
      return [
        r.status,
        r.blake3,
        r.size,
        r.fileId,
        r.fileName,
        r.fileBlake3,
        r.uploadUrl,
        r.attempts,
        r.modifiedAt,
        r.lastProblem,
      ];
    }

    test(
      'only a pending row of the same modification without a link is marked',
      () async {
        await scan('p1', 'photo');
        final result = await reconcile(
          [_candidate('p1', 'photo', 1, size: 111)],
          {_hash(1): _fileId(1)},
        );

        expect(result.marked, 1);
        final r = await row(key('p1', 'photo'));
        expect((r.status, r.fileBlake3, r.fileSize), ('done', _hash(1), 111));
      },
    );

    test(
      'a stored upload of a pending row is cleared once it is done',
      () async {
        final k = key('p1', 'photo');
        await scan('p1', 'photo');
        await ledger.markHashing(k);
        await ledger.recordHash(k, blake3: _hash(5), size: 5);
        await ledger.markUploading(k);
        await ledger.saveUploadState(
          k,
          blake3: _hash(5),
          size: 5,
          idemKey: 'idem',
          uploadUrl: 'https://upload.example/u',
        );
        await ledger.releaseHash(k);
        expect((await row(k)).uploadUrl, isNotNull);

        await reconcile([_candidate('p1', 'photo', 1)], {_hash(1): _fileId(1)});

        final r = await row(k);
        expect(
          (r.status, r.uploadUrl, r.idemKey, r.uploadBlake3, r.uploadSize),
          ('done', null, null, null, null),
        );
      },
    );

    test('a pending row of another modification is left as it is', () async {
      await scan('p1', 'photo', day: 5);
      final before = await snapshot(key('p1', 'photo'));

      final result = await reconcile(
        [_candidate('p1', 'photo', 1, day: 1)],
        {_hash(1): _fileId(1)},
      );

      expect((result.marked, result.kept), (0, 1));
      expect(await snapshot(key('p1', 'photo')), before);
    });

    for (final state in ['hashing', 'uploading', 'linking']) {
      test('a row that is $state is active work and untouched', () async {
        await scan('p1', 'photo');
        final k = key('p1', 'photo');
        await ledger.markHashing(k);
        if (state != 'hashing') {
          await ledger.recordHash(k, blake3: _hash(7), size: 77);
          await ledger.markUploading(k);
        }
        if (state == 'linking') await ledger.markLinking(k);
        final before = await snapshot(k);

        final result = await reconcile(
          [_candidate('p1', 'photo', 1)],
          {_hash(1): _fileId(1)},
        );

        expect((result.marked, result.kept), (0, 1));
        expect(await snapshot(k), before);
      });
    }

    test('done, skipped and failed rows are untouched', () async {
      for (final id in ['d', 's', 'f']) {
        await scan(id, 'photo');
      }
      final done = key('d', 'photo');
      await ledger.markHashing(done);
      await ledger.recordHash(done, blake3: _hash(5), size: 5);
      await ledger.markLinking(done);
      await ledger.markDone(done, fileId: _fileId(5), fileName: 'd.jpg');
      final skipped = key('s', 'photo');
      await ledger.markSkipped(skipped, problem: 'payload-too-large');
      final failed = key('f', 'photo');
      for (var i = 0; i < 3; i++) {
        await ledger.markHashing(failed);
        await ledger.recordFailure(failed, problem: 'file-unreadable');
      }
      final before = [
        await snapshot(done),
        await snapshot(skipped),
        await snapshot(failed),
      ];

      final result = await reconcile(
        [
          _candidate('d', 'photo', 1),
          _candidate('s', 'photo', 1),
          _candidate('f', 'photo', 1),
        ],
        {_hash(1): _fileId(1)},
      );

      expect((result.marked, result.kept), (0, 3));
      expect([
        await snapshot(done),
        await snapshot(skipped),
        await snapshot(failed),
      ], before);
    });

    test('a pending row that already has a link keeps it', () async {
      await scan('p1', 'photo');
      final k = key('p1', 'photo');
      await ledger.markHashing(k);
      await ledger.recordHash(k, blake3: _hash(5), size: 5);
      await ledger.markLinking(k);
      await ledger.markDone(k, fileId: _fileId(5), fileName: 'p1.jpg');
      await scan('p1', 'photo', day: 9); // edited since: pending, link kept
      final before = await snapshot(k);

      final result = await reconcile(
        [_candidate('p1', 'photo', 1, day: 9)],
        {_hash(1): _fileId(1)},
      );

      expect((result.marked, result.kept), (0, 1));
      expect(await snapshot(k), before);
    });
  });

  group('only the chosen device', () {
    test('another device of the ledger is never touched', () async {
      await device('dev-b', folder: _other);
      await ledger.recordScan('dev-b', [
        ScannedResource(
          localId: 'p1',
          resource: 'photo',
          modifiedAt: _t0.add(const Duration(days: 1)),
        ),
      ]);

      await reconcile([_candidate('p1', 'photo', 1)], {_hash(1): _fileId(1)});

      expect((await row(key('p1', 'photo', device: 'dev-a'))).status, 'done');
      final theirs = await row(key('p1', 'photo', device: 'dev-b'));
      expect((theirs.status, theirs.fileId), ('pending', null));
    });

    test(
      'a device whose folder is another one is refused and nothing is written',
      () async {
        await expectLater(
          reconcile(
            [_candidate('p1', 'photo', 1)],
            {_hash(1): _fileId(1)},
            folder: _other,
          ),
          throwsA(
            isA<ContinueRefused>().having(
              (e) => e.reason,
              'reason',
              ContinueRefusal.folderNotBound,
            ),
          ),
        );
        expect(await ledger.asset(key('p1', 'photo')), isNull);
      },
    );

    test('a wrong folder is refused even when nothing matches', () async {
      await expectLater(
        reconcile([_candidate('p1', 'photo', 1)], {}, folder: _other),
        throwsA(isA<ContinueRefused>()),
      );
    });

    test('a device with no bound folder is refused', () async {
      await device('dev-c', folder: null);

      await expectLater(
        reconcile(
          [_candidate('p1', 'photo', 1)],
          {_hash(1): _fileId(1)},
          device: 'dev-c',
        ),
        throwsA(isA<ContinueRefused>()),
      );
    });

    test('an unknown device is refused', () async {
      await expectLater(
        reconcile(
          [_candidate('p1', 'photo', 1)],
          {_hash(1): _fileId(1)},
          device: 'nope',
        ),
        throwsA(
          isA<ContinueRefused>().having(
            (e) => e.reason,
            'reason',
            ContinueRefusal.unknownDevice,
          ),
        ),
      );
    });
  });

  group('resources', () {
    test(
      'a Live Photo is two resources and each is matched by its own content',
      () async {
        final result = await reconcile(
          [_candidate('lp', 'photo', 1), _candidate('lp', 'paired_video', 2)],
          {_hash(1): _fileId(1)},
        );

        expect((result.marked, result.unmatched), (1, 1));
        expect((await row(key('lp', 'photo'))).fileId, _fileId(1));
        expect(
          await ledger.asset(key('lp', 'paired_video')),
          isNull,
          reason: 'the pair is not marked by its photo',
        );
      },
    );

    test('both halves of a Live Photo link to their own files', () async {
      await reconcile(
        [_candidate('lp', 'photo', 1), _candidate('lp', 'paired_video', 2)],
        {_hash(1): _fileId(1), _hash(2): _fileId(2)},
      );

      expect((await row(key('lp', 'photo'))).fileId, _fileId(1));
      expect((await row(key('lp', 'paired_video'))).fileId, _fileId(2));
    });

    test(
      'an edit is told from its original by content, not by position',
      () async {
        // The folder holds the original and an edit; the device's photo now shows the edit and its
        // alternate resource still the original content.
        final result = await reconcile(
          [
            _candidate('e1', 'photo', 2),
            _candidate('e1', 'alternate', 1),
            _candidate('e2', 'photo', 3),
          ],
          {_hash(1): _fileId(1), _hash(2): _fileId(2)},
        );

        expect((result.marked, result.unmatched), (2, 1));
        expect((await row(key('e1', 'photo'))).fileId, _fileId(2));
        expect((await row(key('e1', 'alternate'))).fileId, _fileId(1));
        expect(await ledger.asset(key('e2', 'photo')), isNull);
      },
    );

    test('a resource that is not a ledger resource cannot be a candidate', () {
      expect(
        () => LocalCandidate(
          localId: 'p',
          resource: 'thumbnail',
          modifiedAt: _t0,
          fileName: 'p.jpg',
          blake3: _hash(1),
          size: 1,
        ),
        throwsArgumentError,
      );
    });
  });

  group('one guarded write per match', () {
    test(
      'a match is a single write: no hashing or linking in between',
      () async {
        await scan('p2', 'photo');
        failing.writes.clear();

        await reconcile(
          [_candidate('p1', 'photo', 1), _candidate('p2', 'photo', 2)],
          {_hash(1): _fileId(1), _hash(2): _fileId(2)},
        );

        final states = failing.writes
            .expand((w) => w)
            .whereType<String>()
            .where(
              (v) => const {
                'pending',
                'hashing',
                'uploading',
                'linking',
                'done',
              }.contains(v),
            )
            .toList();
        expect(states, [
          'done',
          'done',
        ], reason: 'no state the row never holds');
        expect(failing.writes, hasLength(2), reason: 'one write per resource');
      },
    );

    for (final existing in [false, true]) {
      test('a failed write rolls back, keeps the earlier match and a retry finishes '
          '(${existing ? 'pending' : 'absent'} row)', () async {
        if (existing) await scan('p2', 'photo');
        final before = existing ? await row(key('p2', 'photo')) : null;
        final candidates = [
          _candidate('p1', 'photo', 1),
          _candidate('p2', 'photo', 2),
          _candidate('p3', 'photo', 3),
        ];
        final files = {
          _hash(1): _fileId(1),
          _hash(2): _fileId(2),
          _hash(3): _fileId(3),
        };
        failing.failFor = 'p2';

        await expectLater(
          reconcile(candidates, files),
          throwsA(isA<LedgerWriteFailed>()),
        );

        failing.failFor = null;
        expect((await row(key('p1', 'photo'))).status, 'done');
        final after = await ledger.asset(key('p2', 'photo'));
        if (existing) {
          expect(after!.status, 'pending');
          expect(
            (after.blake3, after.size, after.fileId, after.attempts),
            (before!.blake3, before.size, before.fileId, before.attempts),
            reason: 'nothing of the failed match is left behind',
          );
        } else {
          expect(after, isNull);
        }
        expect(await ledger.asset(key('p3', 'photo')), isNull);

        final again = await reconcile(candidates, files);
        expect((again.marked, again.kept), (2, 1));
      });
    }

    test('a folder that is rebound meanwhile stops the run at once', () async {
      Iterable<LocalCandidate> candidates() sync* {
        yield _candidate('p1', 'photo', 1);
        // The device's folder is replaced (the old one was deleted) before the next match.
        unawaited(
          ledger.replaceRootFolder('dev-a', _other, expectedOld: _folder),
        );
        yield _candidate('p2', 'photo', 2);
      }

      await expectLater(
        reconcileContinuedDevice(
          ledger,
          deviceId: 'dev-a',
          folderId: _folder,
          files: {_hash(1): _fileId(1), _hash(2): _fileId(2)},
          candidates: candidates(),
        ),
        throwsA(
          isA<ContinueRefused>().having(
            (e) => e.reason,
            'reason',
            ContinueRefusal.folderNotBound,
          ),
        ),
      );

      // The rebinding dropped the earlier link with the folder it pointed into; the second
      // resource was never written for the folder that is gone.
      expect(await ledger.asset(key('p2', 'photo')), isNull);
      final first = await row(key('p1', 'photo'));
      expect((first.status, first.fileId), ('pending', null));
    });
  });

  group('the ledger move', () {
    Future<AdoptOutcome> adopt(
      AssetKey k, {
      String folder = _folder,
      int day = 1,
      String fileId = 'stube:files:file:00000000-0000-4000-8000-000000000001',
    }) => ledger.adoptContinuedFile(
      k,
      folderId: folder,
      modifiedAt: _t0.add(Duration(days: day)),
      takenAt: _t0,
      blake3: _hash(7),
      size: 70,
      fileId: fileId,
      fileName: 'a.jpg',
    );

    test('an absent row is made done in the same write', () async {
      expect(await adopt(key('p1', 'photo')), AdoptOutcome.adopted);

      final r = await row(key('p1', 'photo'));
      expect((r.status, r.fileId, r.fileName), ('done', _fileId(1), 'a.jpg'));
      expect(
        (r.blake3, r.size, r.fileBlake3, r.fileSize),
        (_hash(7), 70, _hash(7), 70),
      );
      expect(r.takenAt, _t0.millisecondsSinceEpoch);
    });

    test('a folder other than the bound one writes nothing', () async {
      expect(
        await adopt(key('p1', 'photo'), folder: _other),
        AdoptOutcome.folderNotBound,
      );
      expect(await ledger.asset(key('p1', 'photo')), isNull);
    });

    test('an unknown device is refused', () async {
      await expectLater(
        adopt(key('p1', 'photo', device: 'nope')),
        throwsA(isA<LedgerUnknownDevice>()),
      );
    });

    test('a pending row of another modification is kept', () async {
      await scan('p1', 'photo', day: 5);

      expect(await adopt(key('p1', 'photo')), AdoptOutcome.kept);
      expect((await row(key('p1', 'photo'))).status, 'pending');
    });

    test('a pending row that has a link is kept', () async {
      await scan('p1', 'photo');
      await ledger.markHashing(key('p1', 'photo'));
      await ledger.recordHash(key('p1', 'photo'), blake3: _hash(3), size: 3);
      await ledger.markLinking(key('p1', 'photo'));
      await ledger.markDone(
        key('p1', 'photo'),
        fileId: _fileId(9),
        fileName: 'old.jpg',
      );
      await ledger.recordScan('dev-a', [
        ScannedResource(
          localId: 'p1',
          resource: 'photo',
          modifiedAt: _t0.add(const Duration(days: 1)),
        ),
      ]);
      await ledger.recordScan('dev-a', [
        ScannedResource(
          localId: 'p1',
          resource: 'photo',
          modifiedAt: _t0.add(const Duration(days: 2)),
        ),
      ]);

      expect(await adopt(key('p1', 'photo'), day: 2), AdoptOutcome.kept);
      expect((await row(key('p1', 'photo'))).fileId, _fileId(9));
    });

    for (final status in ['hashing', 'uploading', 'linking', 'done']) {
      test('a $status row is kept as it is', () async {
        final k = key('p1', 'photo');
        await scan('p1', 'photo');
        await ledger.markHashing(k);
        if (status != 'hashing') {
          await ledger.recordHash(k, blake3: _hash(3), size: 3);
          if (status == 'uploading') await ledger.markUploading(k);
          if (status == 'linking' || status == 'done') {
            await ledger.markLinking(k);
          }
          if (status == 'done') {
            await ledger.markDone(k, fileId: _fileId(9), fileName: 'x.jpg');
          }
        }
        final before = await row(k);

        expect(await adopt(k), AdoptOutcome.kept);

        final after = await row(k);
        expect(
          (after.status, after.blake3, after.fileId),
          (before.status, before.blake3, before.fileId),
        );
      });
    }
  });
}
