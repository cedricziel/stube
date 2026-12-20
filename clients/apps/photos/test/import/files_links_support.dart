import 'dart:async';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:photos/import/files_links.dart';
import 'package:photos/import/files_links_adapter.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'landing_files_support.dart' show openSession;
import 'landing_support.dart';
import 'links_wire_support.dart';
import 'planner_support.dart';
import 'support.dart';

/// The bytes and BLAKE3 of the one item of a test.
final content = bytesOf(70);
final contentHash = blake3Of(content);

/// A queue, a links wire, one session and the real adapter and `ImportLinker`.
final class Links {
  Links._(this.queue, this.wire, this.session, this._dir, this.landingFiles);

  /// A batch `b1` whose landing folder is the wire's, and an item `i1` in
  /// `linking`.
  static Future<Links> open() async {
    final queue = await openQueue(newKey: countingKeys());
    final wire = LinksWire()..claims.add(contentHash);
    final landingFiles = FakeFiles()..adopt(wire.landing, 'Shared to Stube');
    await batch(queue);
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: wire.landing,
      name: 'Shared to Stube',
      now: t0,
    );
    await queue.useLandingFolder('b1', folderId: wire.landing, verifiedAt: t0);
    final (session, dir) = await openSession();
    final links = Links._(queue, wire, session, dir, landingFiles);
    await links.addItem('i1');
    return links;
  }

  final ImportQueue queue;
  final LinksWire wire;
  final AccountSession session;
  final FakeFiles landingFiles;
  final Directory _dir;

  /// What `isCurrent` answers.
  bool current = true;

  /// How often the run was asked whether it is still current.
  int asked = 0;

  /// A cancellation made by the test.
  Completer<void>? cancel;
  Future<void>? cancelFuture;

  DateTime clock = DateTime.utc(2026, 4, 1, 12);

  /// The adapter the app builds, over [over] or the wire.
  SdkFilesLinks adapter({Duration? timeout, http.Client? over}) =>
      SdkFilesLinks.forSession(
        session,
        httpClient: over ?? wire.client,
        isCurrent: () {
          asked++;
          return current;
        },
        onAuthenticationFailure: (_) async {},
        cancel: cancelFuture ?? cancel?.future,
        timeout: timeout ?? const Duration(hours: 1),
      );

  /// A real linker over a fresh adapter.
  ImportLinker linker({FilesLinks? files}) => ImportLinker(
    queue: queue,
    files: files ?? adapter(),
    landing: LandingFolders(
      queue: queue,
      files: landingFiles,
      now: () => clock,
    ),
    now: () => clock,
    jitter: () => 1,
  );

  /// An item of [data] in `linking`.
  Future<void> addItem(
    String id, {
    List<int>? data,
    String? name,
    String batchId = 'b1',
  }) async {
    final bytes = data ?? content;
    await queue.addItem(
      id: id,
      batchId: batchId,
      part: 'single',
      stagedName: '$id.bin',
      displayName: name ?? 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
    await queue.recordHash(id, blake3: blake3Of(bytes), size: bytes.length);
    await queue.decide(
      id,
      ifCreateKey: (await queue.item(id))!.createKey,
      state: 'linking',
      reason: 'blob_present',
    );
  }

  Future<ImportItemRow> row([String id = 'i1']) async =>
      (await queue.item(id))!;

  /// The request the linker would send for the item.
  CreateFileRequest request({
    String name = 'IMG_i1.jpg',
    OnConflict onConflict = OnConflict.fail,
    String? blob,
  }) => CreateFileRequest(
    parent: wire.landing,
    name: name,
    blob: blob ?? contentHash,
    mediaType: 'image/jpeg',
    onConflict: onConflict,
  );

  Future<void> close() async {
    await queue.close();
    await _dir.delete(recursive: true);
  }
}
