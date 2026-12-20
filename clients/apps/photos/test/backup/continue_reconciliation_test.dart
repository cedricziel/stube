// Continuing a backup of an existing device folder (mobile-apps 17.2): what the chosen folder
// holds, as a map from the BLAKE3 of the content to the Files id of the file, is matched against
// local resources whose content was hashed, and exactly the matching ones become `done` in the
// explicitly chosen device's ledger without anything being sent. Real ledger, synthetic
// candidates and a confirmed map; nothing here reads a library, a folder or the network.
import 'package:drift/drift.dart'
    show ApplyInterceptor, QueryExecutor, QueryInterceptor, driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/continue_reconciliation.dart';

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

/// Fails the writes that move a row to `linking`, once armed.
final class _FailLinking extends QueryInterceptor {
  var armed = false;

  /// Answers the move to `linking` the way the ledger does when another writer moved the row.
  var movedByAnother = false;

  @override
  Future<int> runUpdate(
    QueryExecutor executor,
    String statement,
    List<Object?> args,
  ) {
    if (movedByAnother && args.contains('linking')) {
      throw const LedgerInvalidTransition(from: 'done', to: 'linking');
    }
    if (armed && args.contains('linking')) {
      throw StateError('disk full /secret/path');
    }
    return super.runUpdate(executor, statement, args);
  }
}

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late _FailLinking failing;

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
    failing = _FailLinking();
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
          [_candidate('p1', 'photo', 1)],
          {_hash(1): _fileId(1)},
        );

        expect(result.marked, 1);
        expect((await row(key('p1', 'photo'))).status, 'done');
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

  test(
    'a write that fails leaves the row back at pending and stops there',
    () async {
      final first = _candidate('p1', 'photo', 1);
      final second = _candidate('p2', 'photo', 2);
      failing.armed = true;

      await expectLater(
        reconcile(
          [first, second],
          {_hash(1): _fileId(1), _hash(2): _fileId(2)},
        ),
        throwsA(isA<LedgerWriteFailed>()),
      );

      failing.armed = false;
      final r = await row(key('p1', 'photo'));
      expect(
        (r.status, r.blake3, r.size, r.fileId),
        ('pending', null, null, null),
      );
      expect(await ledger.asset(key('p2', 'photo')), isNull);

      final again = await reconcile(
        [first, second],
        {_hash(1): _fileId(1), _hash(2): _fileId(2)},
      );
      expect(again.marked, 2, reason: 'a retry finishes what the failure left');
    },
  );

  test(
    'a row another writer moves meanwhile is theirs and is not released',
    () async {
      failing.movedByAnother = true;

      final result = await reconcile(
        [_candidate('p1', 'photo', 1)],
        {_hash(1): _fileId(1)},
      );

      failing.movedByAnother = false;
      expect((result.marked, result.kept), (0, 1));
      final r = await row(key('p1', 'photo'));
      expect(
        (r.status, r.blake3),
        ('hashing', _hash(1)),
        reason: 'what the other writer holds is not undone',
      );
    },
  );
}
