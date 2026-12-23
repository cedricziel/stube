import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show QueryExecutor;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:photos/import/staging_area.dart';

import 'album_support.dart';
import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';
import 'upload_support.dart';

final class Aborts implements UploadAborter {
  Aborts(this.scope);

  @override
  AccountScope scope;
  final List<String> paths = [];
  bool fails = false;

  /// Runs after an abort went out, with its path.
  Future<void> Function(String path)? after;

  @override
  Future<void> abort(String uploadPath) async {
    paths.add(uploadPath);
    await after?.call(uploadPath);
    if (fails) throw StateError('offline');
  }
}

/// One account's import, run against the synthetic servers.
/// Where a rig's clock, and its staging area's, start.
final clockStart = DateTime.utc(2026, 4, 1, 12);

final class Rig {
  Rig._(
    this.queue,
    this.area,
    this.stagingWorld,
    this.shared,
    this._now,
    this.abortTimeout,
    this.abortBudget,
  );

  final Duration abortTimeout;
  final Duration abortBudget;

  final List<SendConditions> _now;

  /// What the session and the network are now.
  SendConditions get now => _now.single;
  set now(SendConditions value) => _now[0] = value;

  static Future<Rig> open({
    QueryExecutor? executor,
    Rig? restartOf,
    AccountScope scope = ada,
    Duration abortTimeout = const Duration(seconds: 10),
    Duration abortBudget = const Duration(seconds: 30),
    ElapsedClock Function()? abortClock,
  }) async {
    // The staged share is confirmed on the rig's own clock, so a share is never a month old at its
    // first look (the 7-day prompt reads the confirmation time against the engine's clock).
    final stagingWorld =
        restartOf?.stagingWorld ?? (staging.World()..now = clockStart);
    final conditions = <SendConditions>[
      SendConditions(
        network: const NetworkState(link: NetworkLink.wifi),
        session: scope,
        household: 'h1',
      ),
    ];
    final queue = await openQueue(
      executor: executor,
      scope: scope,
      newKey: countingKeys(),
      conditions: () => conditions.single,
    );
    final rig = Rig._(
      queue,
      stagingWorld.area(scope, epoch: queue.epoch),
      stagingWorld,
      restartOf?.shared ?? Shared(),
      conditions,
      abortTimeout,
      abortBudget,
    );
    rig._startAbortClock = abortClock;
    rig._wire(restartOf);
    return rig;
  }

  final ImportQueue queue;
  final StagingArea area;
  final staging.World stagingWorld;
  final Shared shared;
  DateTime clock = clockStart;

  FakeFilesLinks get files => shared.files;
  FakeFiles get landingFiles => shared.landingFiles;
  FakeAlbums get albums => shared.albums;
  late final FakeUploads uploads;
  late final Aborts aborts = Aborts(queue.scope);
  late final ImportUploader uploader;
  late final ImportLinker linker;
  late final LandingFolders landing;
  late final AlbumAdder adder;
  late final ImportPlanner planner;
  late final FakeServer plannerServer = FakeServer();
  final FakeSource plannerSource = FakeSource();
  late final ImportCancellation cancellation;
  ElapsedClock Function()? _startAbortClock;
  bool stagingDeleteFails = false;
  bool unadoptedDeleteFails = false;

  /// Runs before a batch's staging is deleted, and before the sweep of staging
  /// that has no row.
  Future<void> Function(String batchId)? beforeStagingDelete;
  Future<void> Function()? beforeUnadopted;

  void _wire(Rig? old) {
    uploads = FakeUploads(queue, onStored: files.claims.add);
    if (old != null) uploads.byKey.addAll(old.uploads.byKey);
    uploader = ImportUploader(
      queue: queue,
      uploads: uploads,
      sources: const NoSources(),
      now: () => clock,
      jitter: () => 1,
    );
    landing = LandingFolders(
      queue: queue,
      files: landingFiles,
      now: () => clock,
    );
    linker = ImportLinker(
      queue: queue,
      files: files,
      landing: landing,
      now: () => clock,
      jitter: () => 1,
    );
    adder = AlbumAdder(
      queue: queue,
      library: albums,
      albums: albums,
      now: () => clock,
      jitter: () => 1,
    );
    planner = ImportPlanner(
      queue: queue,
      source: plannerSource,
      library: plannerServer,
      blobs: plannerServer,
    );
    cancellation = ImportCancellation.withCallbacks(
      queue: queue,
      uploads: aborts,
      boundEpoch: area.epoch,
      now: () => clock,
      startClock: _startAbortClock,
      deleteStaging: (id) async {
        await beforeStagingDelete?.call(id);
        if (stagingDeleteFails) throw const FileSystemException('busy');
        await area.deleteBatch(id);
      },
      abortTimeout: abortTimeout,
      abortBudget: abortBudget,
      deleteUnadopted: () async {
        await beforeUnadopted?.call();
        if (unadoptedDeleteFails) throw const FileSystemException('busy');
        return area.deleteAll();
      },
    );
  }

  static String hashOf(int n) => blake3Of(bytesOf(n));

  Future<void> shareBatch(
    String id, {
    String? album,
    bool stageFiles = true,
  }) async {
    await queue.createBatch(
      id: id,
      owner: queue.scope,
      householdId: 'h1',
      createdAt: t0,
      albumId: album,
      albumRole: album == null ? null : 'owner',
    );
    if (album != null) {
      await queue.acknowledgeAudience(
        id,
        albumId: album,
        role: 'owner',
        shared: false,
        now: t0,
      );
    }
    if (await queue.landingFolder('h1') == null) {
      await queue.recordLandingFolder(
        owner: queue.scope,
        householdId: 'h1',
        folderId: FakeFilesLinks.landing,
        name: 'Shared to Stube',
        now: t0,
      );
    }
    await queue.useLandingFolder(
      id,
      folderId: FakeFilesLinks.landing,
      verifiedAt: t0,
    );
    if (stageFiles) await staging.stage(area, id, ['$id-file']);
  }

  /// An item in [state] ('uploading', 'linking', or one with a file: 'linked').
  Future<void> addItem(
    String id,
    String batchId,
    String state, {
    int n = 1,
  }) async {
    final data = bytesOf(n);
    await queue.addItem(
      id: id,
      batchId: batchId,
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: data.length,
    );
    await queue.recordHash(id, blake3: hashOf(n), size: data.length);
    await queue.decide(
      id,
      ifCreateKey: (await queue.item(id))!.createKey,
      state: 'uploading',
    );
    if (state == 'uploading') return;
    await queue.recordUploaded(id, identity: await queue.identity(id));
    if (state == 'linking') return;
    await queue.recordLinked(
      id,
      identity: await queue.identity(id),
      fileId: 'stube:files:file:$id',
    );
  }

  /// An item with a server upload open (the upload was killed after it began).
  Future<void> openUpload(String id, String batchId, {int n = 1}) async {
    await addItem(id, batchId, 'uploading', n: n);
    uploads.script.add(const Killed());
    await uploader.upload(id);
    if ((await row(id)).uploadPath == null) throw StateError('no open upload');
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  Future<void> dispose() async {
    await queue.close();
  }
}

final class Shared {
  final FakeFilesLinks files = FakeFilesLinks();
  final FakeFiles landingFiles = FakeFiles()
    ..adopt(FakeFilesLinks.landing, 'Shared to Stube');
  final FakeAlbums albums = FakeAlbums();
}
