import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show QueryExecutor;
import 'package:drift/native.dart';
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
      conditions: () => state.now,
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
  DateTime clock = DateTime.utc(2026, 4, 1, 12);
}

void main() {
  late World w;

  setUp(() async {
    w = await World.open();
  });
  tearDown(() => w.queue.close());

  group('the network policy', () {
    test('mobile_data_without_opt_in_waits_for_wifi', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      final out = await w.uploader.upload('i1');

      expect(out.step, UploadStep.waiting);
      expect(out.reason, 'waiting_for_wifi');
      expect(w.uploads.calls, isEmpty, reason: 'nothing was sent');
      final r = await w.row('i1');
      expect((r.state, r.attempts, r.nextAttemptAt), ('uploading', 0, null));

      w.now = World.normal;
      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
      expect(w.uploads.calls, hasLength(1), reason: 'resumes on Wi-Fi');
    });

    for (final (name, net) in <(String, NetworkState)>[
      ('a_metered_wifi', NetworkState(link: NetworkLink.wifi, metered: true)),
      (
        'a_wifi_in_data_saver',
        NetworkState(link: NetworkLink.wifi, constrained: true),
      ),
    ]) {
      test('${name}_counts_as_mobile_data', () async {
        await w.shareBatch('b1');
        await w.addUploading('i1', 'b1');
        w.now = SendConditions(network: net, session: ada, household: 'h1');

        final out = await w.uploader.upload('i1');

        expect(
          (out.step, out.reason),
          (UploadStep.waiting, 'waiting_for_wifi'),
        );
        expect(w.uploads.calls, isEmpty);
      });
    }

    test('no_network_waits_offline', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: NetworkState(link: NetworkLink.none),
        session: ada,
        household: 'h1',
      );

      final out = await w.uploader.upload('i1');

      expect((out.step, out.reason), (UploadStep.waiting, 'offline'));
      expect(w.uploads.calls, isEmpty);
    });

    test('per_share_opt_in_applies_to_that_batch_only', () async {
      await w.shareBatch('b1', cellularOk: true);
      await w.shareBatch('b2');
      await w.addUploading('i1', 'b1');
      await w.addUploading('i2', 'b2', n: 2);
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
      final other = await w.uploader.upload('i2');

      expect(
        (other.step, other.reason),
        (UploadStep.waiting, 'waiting_for_wifi'),
      );
      expect(w.uploads.calls, hasLength(1));
      expect((await w.queue.batch('b2'))!.cellularOk, isFalse);
    });

    test('the_opt_in_can_be_given_and_taken_back_for_one_batch', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );
      expect((await w.uploader.upload('i1')).step, UploadStep.waiting);

      await w.queue.allowCellular('b1', allowed: true);
      expect((await w.queue.batch('b1'))!.cellularOk, isTrue);
      await w.queue.allowCellular('b1', allowed: false);

      expect((await w.uploader.upload('i1')).step, UploadStep.waiting);
      expect(w.uploads.calls, isEmpty);
    });

    test('opting_in_later_changes_that_batch_and_no_other', () async {
      await w.shareBatch('b1');
      await w.shareBatch('b2');
      await w.addUploading('i1', 'b1');
      await w.addUploading('i2', 'b2', n: 2);
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      await w.queue.allowCellular('b1', allowed: true);

      expect((await w.queue.batch('b2'))!.cellularOk, isFalse);
      expect((await w.uploader.upload('i2')).step, UploadStep.waiting);
      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
    });

    test('roaming_never_uploads', () async {
      await w.shareBatch('b1', cellularOk: true);
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: NetworkState(link: NetworkLink.cellular, roaming: true),
        session: ada,
        household: 'h1',
      );

      final out = await w.uploader.upload('i1');

      expect((out.step, out.reason), (UploadStep.waiting, 'roaming'));
      expect(w.uploads.calls, isEmpty, reason: 'not even with the opt-in');
    });

    test('the_link_step_asks_the_policy_before_its_request', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      await w.queue.recordUploaded(
        'i1',
        identity: await w.queue.identity('i1'),
      );
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      final out = await w.linker.link('i1');

      expect(
        (out.result, out.reason),
        (LinkResult.waiting, 'waiting_for_wifi'),
      );
      expect(w.files.sent, isEmpty);
      expect(w.files.reads, isEmpty);
    });

    test('a_network_that_changes_during_an_upload_stops_the_follow_up', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      // The upload is in flight when the phone leaves Wi-Fi: it was sent under
      // a policy that allowed it, so its answer is recorded; the link that
      // follows is claimed again and waits.
      w.uploads.during = () async {
        w.now = const SendConditions(
          network: cellular,
          session: ada,
          household: 'h1',
        );
      };

      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
      final link = await w.linker.link('i1');

      expect(
        (link.result, link.reason),
        (LinkResult.waiting, 'waiting_for_wifi'),
      );
      expect(w.files.sent, isEmpty);
      expect((await w.row('i1')).state, 'linking');

      w.now = World.normal;
      expect((await w.linker.link('i1')).result, LinkResult.linked);
    });

    test('a_policy_that_denies_during_the_album_list_posts_nothing', () async {
      await w.shareBatch('b1', album: 'album-1');
      await w.queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'IMG_i1.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await w.queue.recordHash('i1', blake3: World.hashOf(1), size: 64);
      await w.queue.decide(
        'i1',
        ifCreateKey: (await w.row('i1')).createKey,
        state: 'linking',
      );
      await w.queue.recordLinked(
        'i1',
        identity: await w.queue.identity('i1'),
        fileId: 'stube:files:file:i1',
      );
      w.albums.library[World.hashOf(1)] = 'stube:photos:asset:i1';
      w.albums.afterList = () async {
        w.albums.afterList = null;
        w.now = const SendConditions(
          network: cellular,
          session: ada,
          household: 'h1',
        );
      };

      final out = await w.adder.step('i1');

      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'waiting_for_wifi');
      expect(w.albums.adds, isEmpty, reason: 'checked again right before');
      w.now = World.normal;
      expect((await w.adder.step('i1')).result, AlbumResult.added);
      expect(w.albums.adds, hasLength(1));
    });

    test('the_planner_sends_no_lookup_while_the_policy_denies', () async {
      await w.shareBatch('b1');
      await w.queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'IMG_i1.jpg',
        mediaType: 'image/jpeg',
        size: bytesOf(1).length,
      );
      w.source.files['i1.bin'] = bytesOf(1);
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      final report = await w.planner.plan('b1');

      expect(report.pausedFor, 'waiting_for_wifi');
      expect(w.plannerServer.lookups, isEmpty);
      expect(w.plannerServer.checks, isEmpty);
      expect(report.decisions, isEmpty);

      w.now = World.normal;
      final again = await w.planner.plan('b1');
      expect(again.pausedFor, isNull);
      expect(again.decisions.values, [PlanDecision.upload]);
    });

    test('the_planner_asks_again_before_the_blob_check', () async {
      await w.shareBatch('b1');
      await w.queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'IMG_i1.jpg',
        mediaType: 'image/jpeg',
        size: bytesOf(1).length,
      );
      w.source.files['i1.bin'] = bytesOf(1);
      final gate = w.plannerServer.lookupGate = Completer<void>();
      // The lookup goes out on Wi-Fi and is held; the phone leaves Wi-Fi
      // before it answers, so the blob check never goes out.
      final plan = w.planner.plan('b1');
      while (w.plannerServer.lookups.isEmpty) {
        await Future<void>.delayed(Duration.zero);
      }
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );
      gate.complete();

      final report = await plan;

      expect(report.pausedFor, 'waiting_for_wifi');
      expect(w.plannerServer.checks, isEmpty);
      expect(report.decisions, isEmpty);
    });

    test('landing_folder_checks_make_no_request_while_denied', () async {
      await w.shareBatch('b1');
      w.now = const SendConditions(
        network: cellular,
        session: ada,
        household: 'h1',
      );

      final out = await w.landing.prepare('b1');

      expect(out.isReady, isFalse);
      expect(out.reason, 'waiting_for_wifi');
      expect(w.landingFiles.calls, 0);
      expect((await w.queue.batch('b1'))!.state, isNot('held'));
    });
  });

  group('the account and household a batch is bound to', () {
    for (final (name, session) in <(String, AccountScope)>[
      ('another_account', grace),
      (
        'another_server',
        AccountScope(server: 'https://other.example', account: 'ada'),
      ),
    ]) {
      test(
        'batch_bound_to_confirmed_account_never_uses_${name}s_token',
        () async {
          await w.shareBatch('b1', album: 'album-1');
          await w.addUploading('i1', 'b1');
          w.now = SendConditions(
            network: wifi,
            session: session,
            household: 'h1',
          );

          final up = await w.uploader.upload('i1');

          expect(
            (up.step, up.reason),
            (UploadStep.waiting, 'account_mismatch'),
          );
          expect(w.uploads.calls, isEmpty);
          await w.queue.recordUploaded(
            'i1',
            identity: await w.queue.identity('i1'),
          );
          final link = await w.linker.link('i1');
          expect(link.reason, 'account_mismatch');
          expect(w.files.sent, isEmpty);
          expect(w.files.reads, isEmpty);
          expect(await w.queue.sendBlockFor('b1'), 'account_mismatch');
        },
      );
    }

    test('a_signed_out_session_sends_nothing', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: wifi,
        session: null,
        household: null,
      );

      final up = await w.uploader.upload('i1');

      expect((up.step, up.reason), (UploadStep.waiting, 'account_mismatch'));
      expect(w.uploads.calls, isEmpty);
    });

    test('household_mismatch_parks_the_batch_without_sending', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: wifi,
        session: ada,
        household: 'h2',
      );

      final up = await w.uploader.upload('i1');

      expect((up.step, up.reason), (UploadStep.waiting, 'household_mismatch'));
      expect(w.uploads.calls, isEmpty);
      final r = await w.row('i1');
      expect((r.state, r.attempts), ('uploading', 0), reason: 'parked, kept');
      expect((await w.queue.batch('b1'))!.state, isNot('held'));
      expect(await w.queue.landingFolder('h2'), isNull);

      w.now = World.normal;
      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
    });

    test('a_session_without_a_household_sends_nothing', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      w.now = const SendConditions(
        network: wifi,
        session: ada,
        household: null,
      );

      expect((await w.uploader.upload('i1')).reason, 'household_mismatch');
    });

    test('the_planner_and_landing_check_pause_for_another_household', () async {
      await w.shareBatch('b1');
      w.now = const SendConditions(
        network: wifi,
        session: ada,
        household: 'h2',
      );
      await w.queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'IMG_i1.jpg',
        mediaType: 'image/jpeg',
        size: bytesOf(1).length,
      );
      w.source.files['i1.bin'] = bytesOf(1);

      expect((await w.planner.plan('b1')).pausedFor, 'household_mismatch');
      expect((await w.landing.prepare('b1')).reason, 'household_mismatch');
      expect(w.plannerServer.lookups, isEmpty);
      expect(w.landingFiles.calls, 0);
    });

    test('switching_the_active_account_does_not_redirect_the_batch', () async {
      await w.shareBatch('b1', album: 'album-1');
      await w.addUploading('i1', 'b1');
      w.albums.library[World.hashOf(1)] = 'stube:photos:asset:i1';
      // The person switches to another account while the link request is in
      // flight: it was sent for the right account and is recorded; the album
      // step that follows is claimed again and does not go.
      w.files.afterCall = (call) async {
        if (call != 'create') return;
        w.files.afterCall = null;
        w.now = const SendConditions(
          network: wifi,
          session: grace,
          household: 'h1',
        );
      };
      expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
      expect((await w.linker.link('i1')).result, LinkResult.linked);

      final album = await w.adder.step('i1');

      expect(album.result, AlbumResult.retryLater);
      expect(album.reason, 'account_mismatch');
      expect(w.albums.calls, isEmpty, reason: 'no request for the album');
      expect((await w.row('i1')).state, 'waiting_asset');

      w.now = World.normal;
      expect((await w.adder.step('i1')).result, AlbumResult.added);
      expect(w.albums.adds.single.album, 'album-1');
    });

    test('a_held_follow_up_is_not_sent_after_the_session_changed', () async {
      await w.shareBatch('b1');
      await w.addUploading('i1', 'b1');
      var held = false;
      w.uploads.during = () async {
        held = true;
        w.now = const SendConditions(
          network: wifi,
          session: ada,
          household: 'h2',
        );
      };

      await w.uploader.upload('i1');
      final link = await w.linker.link('i1');

      expect(held, isTrue);
      expect(link.reason, 'household_mismatch');
      expect(w.files.sent, isEmpty);
    });

    test(
      'a_restart_keeps_the_wait_and_resumes_when_the_world_allows',
      () async {
        final dir = Directory.systemTemp.createTempSync('stube-net-');
        addTearDown(() => dir.deleteSync(recursive: true));
        final file = File('${dir.path}/queue.db');
        await w.queue.close();
        w = await World.open(executor: NativeDatabase(file));
        await w.shareBatch('b1', cellularOk: false);
        await w.addUploading('i1', 'b1');
        w.now = const SendConditions(
          network: cellular,
          session: ada,
          household: 'h1',
        );
        expect((await w.uploader.upload('i1')).step, UploadStep.waiting);
        final before = w;
        await w.queue.close();

        w = await World.open(executor: NativeDatabase(file), restartOf: before);

        expect(
          (await w.uploader.upload('i1')).reason,
          'waiting_for_wifi',
          reason: 'the new handles read the same conditions',
        );
        expect(w.uploads.calls, isEmpty);
        w.now = World.normal;
        expect((await w.uploader.upload('i1')).step, UploadStep.uploaded);
        expect((await w.queue.batch('b1'))!.cellularOk, isFalse);
      },
    );
  });
}
