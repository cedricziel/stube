import 'dart:async';

import 'package:drift/drift.dart' show QueryExecutor;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/landing_folder.dart';

import 'album_support.dart';
import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';
import 'upload_support.dart';

const wifi = NetworkState(link: NetworkLink.wifi);
const cellular = NetworkState(link: NetworkLink.cellular);

/// The steps of one account's import, run against the synthetic servers, with
/// conditions the test changes while things are in flight.
final class World {
  World._(this.queue, this.state);

  static Future<World> open({
    QueryExecutor? executor,
    SendConditions? start,
    World? restartOf,
    DateTime Function()? now,
  }) async {
    final state = restartOf?.state ?? WorldState(start ?? World.normal);
    final queue = await openQueue(
      executor: executor,
      newKey: countingKeys(),
      conditions: () => (state.reader ?? () => state.now)(),
    );
    final world = World._(queue, state);
    world.clock = now ?? (() => state.clock);
    world._wire(restartOf);
    return world;
  }

  static const normal = SendConditions(
    network: wifi,
    session: ada,
    household: 'h1',
  );

  final ImportQueue queue;
  final WorldState state;
  late DateTime Function() clock;

  late final FakeServer plannerServer = FakeServer();
  late final FakeSource source = FakeSource();
  late final FakeFilesLinks files;
  late final FakeFiles landingFiles;
  late final FakeUploads uploads;
  late final FakeAlbums albums;
  late final ImportPlanner planner;
  late final ImportUploader uploader;
  late final ImportLinker linker;
  late final LandingFolders landing;
  late final AlbumAdder adder;

  SendConditions get now => state.now;
  set now(SendConditions value) => state.now = value;

  void _wire(World? old) {
    files = old?.files ?? (FakeFilesLinks()..claims.add(hashOf(1)));
    landingFiles =
        old?.landingFiles ??
        (FakeFiles()..adopt(FakeFilesLinks.landing, 'Shared to Stube'));
    albums = old?.albums ?? FakeAlbums();
    uploads = FakeUploads(queue, onStored: files.claims.add, shared: null);
    if (old != null) uploads.byKey.addAll(old.uploads.byKey);
    planner = ImportPlanner(
      queue: queue,
      source: source,
      library: plannerServer,
      blobs: plannerServer,
    );
    uploader = ImportUploader(
      queue: queue,
      uploads: uploads,
      sources: const NoSources(),
      now: () => clock(),
      jitter: () => 1,
    );
    landing = LandingFolders(
      queue: queue,
      files: landingFiles,
      now: () => clock(),
    );
    linker = ImportLinker(
      queue: queue,
      files: files,
      landing: landing,
      now: () => clock(),
      jitter: () => 1,
    );
    adder = AlbumAdder(
      queue: queue,
      library: albums,
      albums: albums,
      now: () => clock(),
      jitter: () => 1,
    );
  }

  static String hashOf(int n) => blake3Of(bytesOf(n));

  Future<void> shareBatch(
    String id, {
    String household = 'h1',
    bool cellularOk = false,
    String? album,
  }) async {
    await queue.createBatch(
      id: id,
      owner: queue.scope,
      householdId: household,
      createdAt: t0,
      cellularOk: cellularOk,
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
    if (await queue.landingFolder(household) == null) {
      await queue.recordLandingFolder(
        owner: queue.scope,
        householdId: household,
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
  }

  /// An item whose bytes the server does not hold yet.
  Future<void> addUploading(String id, String batchId, {int n = 1}) async {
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
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;
}

final class WorldState {
  WorldState(this.now);

  SendConditions now;
  SendConditions Function()? reader;
  DateTime clock = DateTime.utc(2026, 4, 1, 12);
}
