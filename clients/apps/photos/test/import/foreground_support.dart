import 'dart:async';

import 'package:drift/drift.dart' show QueryExecutor;
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_upload_state_store.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:photos/import/library_adapters.dart'
    show importRequestHashLimit;
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staged_files.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';

import 'cancel_support.dart';
import 'real_upload_support.dart';
import 'share_intake_support.dart';
import 'support.dart';

/// Hands the household's claim on a blob to the Files fake once an upload
/// stored it, as the real server does.
final class ClaimingUploads implements BlobUploads {
  ClaimingUploads(this.inner, this.onStored);

  final BlobUploads inner;
  final void Function(String blake3) onStored;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    void Function(int bytes)? onProgress,
  }) async {
    final result = await inner.upload(
      itemKey: itemKey,
      blake3: blake3,
      size: size,
      source: source,
      cancel: cancel,
      onProgress: onProgress,
    );
    if (result is UploadCompleted || result is UploadAlreadyPresent) {
      onStored(blake3);
    }
    return result;
  }
}

/// Waits (briefly, in real time) until [done] holds.
Future<void> until(bool Function() done) async {
  for (var i = 0; i < 400 && !done(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
  if (!done()) throw StateError('the condition never held');
}

/// The bytes the fake platform writes for an item of [size].
List<int> shared(int size) => List<int>.filled(size, 7);

/// The foreground import over the real intake, queue, planner, uploader and
/// linker, against synthetic servers; only the transports are fake.
final class Harness {
  Harness._(this.rig, this.server);

  final Rig rig;
  final FakeBridge bridge = FakeBridge();
  final Reader reader = Reader();

  /// The server; a restarted harness keeps the one it had, so its log is the
  /// whole history.
  final MiniUploadServer server;
  late final ShareIntake intake;
  late final ForegroundImport engine;
  late final StagedFiles files = StagedFiles(rig.area);
  late final ImportPlanner planner;
  late final ImportUploader uploader;
  final List<ImportProgress> events = [];

  /// The batches the engine said the library has new photos for.
  final List<String> libraryChanges = [];

  /// The server stores the bytes of an upload but the household holds no claim on them (the blob
  /// was lost after the upload said it was there): a create then answers 404.
  bool loseClaims = false;

  /// Lets the held server answer go; set by a test that holds one.
  late void Function() release;
  int _batches = 0;

  static Future<Harness> open({
    AccountScope scope = ada,
    StagedSource Function(StagedFiles files)? readWith,
    Duration watchEvery = const Duration(milliseconds: 10),
    Future<void> Function()? beforeCheck,
    Future<void> Function(String batchId)? beforeRecover,
    Future<void> Function(String batchId)? beforeJoin,
    QueryExecutor? executor,
    Harness? restartOf,
    bool albumStep = false,
    Future<void> Function()? refreshConditions,
    Duration networkRetryEvery = const Duration(seconds: 5),
    Duration staleEvery = const Duration(hours: 1),
    int? libraryCheckLimit,
    List<Duration>? libraryLooks,
  }) async {
    final h = Harness._(
      await Rig.open(
        scope: scope,
        executor: executor,
        restartOf: restartOf?.rig,
      ),
      restartOf?.server ?? MiniUploadServer(),
    );
    if (restartOf != null) h.rig.clock = restartOf.rig.clock;
    h.intake = ShareIntake(
      gate: ShareGate(
        read: h.reader.call,
        area: h.rig.area,
        queue: h.rig.queue,
      ),
      bridge: h.bridge,
      newBatchId: () => 'b${++h._batches}',
    );
    final queue = h.rig.queue;
    h.planner = ImportPlanner(
      queue: queue,
      source: readWith == null ? h.files : readWith(h.files),
      library: h.rig.plannerServer,
      blobs: h.rig.plannerServer,
    );
    h.uploader = ImportUploader(
      queue: queue,
      uploads: ClaimingUploads(
        ResumableBlobUploads(
          ResumableUploader(
            client: StubeClient(
              baseUrl: Uri.parse('https://home.example.org'),
              bearerToken: () => 'tok',
              httpClient: h.server.client,
            ),
            store: ImportUploadStateStore(queue),
            chunkBytes: 8,
          ),
        ),
        (blake3) {
          if (!h.loseClaims) h.rig.files.claims.add(blake3);
        },
      ),
      sources: h.files,
      now: () => h.rig.clock,
      jitter: () => 1,
    );
    h.engine = ForegroundImport(
      intake: h.intake,
      queue: queue,
      area: h.rig.area,
      planner: h.planner,
      uploader: h.uploader,
      linker: h.rig.linker,
      landing: h.rig.landing,
      cancellation: h.rig.cancellation,
      watchEvery: watchEvery,
      refreshConditions: refreshConditions,
      networkRetryEvery: networkRetryEvery,
      staleEvery: staleEvery,
      library: h.rig.plannerServer,
      libraryCheckLimit: libraryCheckLimit ?? importRequestHashLimit,
      now: () => h.rig.clock,
      beforeCheck: beforeCheck,
      beforeRecover: beforeRecover,
      beforeJoin: beforeJoin,
      albumAdder: albumStep ? h.rig.adder : null,
      libraryLooks: libraryLooks ?? const [],
    );
    h.engine.progress.listen(h.events.add);
    h.engine.libraryChanged.listen(h.libraryChanges.add);
    return h;
  }

  /// Stages the share the platform holds now, as [account] under [generation].
  Future<StagedShare> stage({
    EligibleAccount account = h1,
    int generation = 1,
  }) async {
    final outcome = await intake.stage(bridge.active!, account, generation);
    return (outcome as Staged).share;
  }

  /// The process dies: the database handle goes, the staged files and the
  /// server's state stay. Whatever the engine was doing is abandoned.
  Future<void> crash() async {
    await bridge.dispose();
    await rig.dispose();
  }

  Future<void> dispose() async {
    await bridge.dispose();
    await rig.dispose();
    rig.stagingWorld.dispose();
  }
}
