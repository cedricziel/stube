/// Verified desktop downloads shared by the standalone client and Hub.
library;

import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart'
    show
        FilesApi,
        FolderObservation,
        StubeClient,
        SyncPairingContact,
        SyncPairingContactCheck,
        SyncPairingContactRegister,
        SyncPairingContactStopped;

import 'hashing.dart';
import 'reviewed_edit.dart';
import 'stube_core.dart';
import 'upload.dart';

/// BLAKE3, in the same form as Files listings.
String digest(List<int> bytes) => (Blake3Hasher()..update(bytes)).finalizeHex();

/// Exclude hidden editor state, path separators and confusing display names.
bool safeName(String name, {bool allowHidden = false}) =>
    name.isNotEmpty &&
    name != '.' &&
    name != '..' &&
    (allowHidden || !name.startsWith('.')) &&
    name.trim() == name &&
    !RegExp(r'[/\\\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ufffd]')
        .hasMatch(name);

/// Direct children only. Read every page before displaying the choices.
Future<List<FilesNode>> choices(
  StubeClient client, {
  void Function()? guard,
  Future<void>? abortTrigger,
}) async {
  final files = FilesBackupClient(client);
  final home = await files.homeRoot(abortTrigger: abortTrigger);
  return (await children(
    files,
    home,
    guard: guard,
    abortTrigger: abortTrigger,
  )).where((item) => item.kind == 'folder' && item.managed).toList();
}

/// Fetches a complete listing, refusing misplaced nodes or repeated cursors.
Future<List<FilesNode>> children(
  FilesBackupClient files,
  String parent, {
  void Function()? guard,
  Future<void>? abortTrigger,
}) async {
  final items = <FilesNode>[];
  final seen = <String>{};
  String? cursor;
  do {
    guard?.call();
    final page = await files.listChildren(
      parent,
      cursor: cursor,
      abortTrigger: abortTrigger,
    );
    for (final item in page.items) {
      if (item.parent != parent) throw const FilesAnswerMalformed('parent');
      items.add(item);
    }
    cursor = page.nextCursor;
    if (cursor != null && !seen.add(cursor)) {
      throw const FilesAnswerMalformed('cursor');
    }
  } while (cursor != null);
  return items;
}

/// An eligible, unambiguous direct document.
bool eligibleDocument(FilesNode node, List<FilesNode> items) =>
    node.managed &&
    node.kind == 'file' &&
    node.blake3 != null &&
    (node.size ?? 0) <= 16 * 1024 * 1024 &&
    safeName(node.name) &&
    items
            .where((n) => n.name.toLowerCase() == node.name.toLowerCase())
            .length ==
        1;

/// Downloaded bytes did not match the listed digest.
final class DownloadMismatch extends StateError {
  /// Record the digest that arrived for a fresh node comparison.
  DownloadMismatch(this.received) : super('Changed during download');

  /// BLAKE3 of the bytes received.
  final String received;
}

/// Verify the actual stream regardless of its advertised length.
Future<List<int>> verifiedDownload(
  StubeClient client,
  FilesNode node, {
  bool Function()? active,
}) async {
  final stream = await client.getStream(
    '/api/files/v1/files/${node.id.split(':').last}/content',
  );
  final bytes = <int>[];
  await for (final chunk in stream) {
    if (active?.call() == false) throw StateError('Stopped');
    if (bytes.length + chunk.length > 16 * 1024 * 1024) {
      throw StateError('Document over 16 MiB');
    }
    bytes.addAll(chunk);
  }
  final received = digest(bytes);
  if (received != node.blake3) {
    throw DownloadMismatch(received);
  }
  return bytes;
}

/// The server did not confirm that this Mac may keep syncing. Nothing moves.
final class TransferBlocked implements Exception {
  /// A refusal and a failed check mean the same, so there is no detail.
  const TransferBlocked();
}

/// What the server holds for one pairing. Only [reported] permits a transfer.
enum PairingState {
  /// Syncing.
  reported,

  /// Another device asked this Mac to stop.
  stopRequested,

  /// This Mac confirmed that it disconnected.
  stopped,

  /// No answer, another pairing or a state this version does not know.
  unknown;

  static PairingState _parse(String state) => switch (state) {
    'reported' => reported,
    'stop_requested' => stopRequested,
    'stopped' => stopped,
    _ => unknown,
  };
}

/// One of the member's Macs that reported for a folder. [label] is its preset.
typedef ReportedPairing = ({String id, String label, PairingState state});

/// Short display code from the random tail, never used to address requests.
String pairingCode(String id) => id.substring(30).toUpperCase();

/// Counts from one receive-only pass. No local edit is sent to Files.
typedef CopyResult = ({
  int verified,
  int different,
  int skipped,
  bool reported,
});

/// The signed-in household's managed desktop folders.
final class DesktopFolder {
  /// Bind to one account and screen lifetime. [permit] throws unless the next
  /// file request may leave. It runs before each of them, retries included.
  DesktopFolder({
    required Uri baseUrl,
    required http.Client httpClient,
    Future<void>? abortTrigger,
    required bool Function() isCurrent,
    AccountSessionAuthHandler? auth,
    Future<void> Function()? permit,
  }) : _session = auth?.session,
       _active = isCurrent,
       _permit = permit,
       _client = StubeClient(
         baseUrl: baseUrl,
         defaultAbortTrigger: abortTrigger,
         httpClient: ActiveTransport(httpClient, isCurrent, permit),
         auth: auth,
       );

  /// Use the same credentials and revocation path as the rest of Hub.
  DesktopFolder.forSession(
    AccountSession session, {
    required http.Client httpClient,
    Future<void>? abortTrigger,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession) onAuthenticationFailure,
    Future<void> Function()? permit,
  }) : this(
         baseUrl: session.server.origin,
         abortTrigger: abortTrigger,
         httpClient: httpClient,
         auth: AccountSessionAuthHandler(
           session,
           isCurrent: isCurrent,
           onAuthenticationFailure: onAuthenticationFailure,
         ),
         isCurrent: isCurrent,
         permit: permit,
       );

  final Future<void> Function()? _permit;
  final AccountSession? _session;
  final StubeClient _client;
  final bool Function() _active;
  void _check() {
    if (!_active()) throw StateError('Stopped');
  }

  /// Throws unless staged bytes may be placed on this Mac right now.
  Future<void> permitted() async {
    _check();
    await _permit?.call();
    _check();
  }

  /// List direct managed folders in Home.
  Future<List<FilesNode>> folders({Future<void>? abortTrigger}) async {
    _check();
    final result = await choices(
      _client,
      guard: _check,
      abortTrigger: abortTrigger,
    );
    _check();
    return result.where((node) => safeName(node.name)).toList();
  }

  /// Read every page of a folder for a one-time recursive copy.
  Future<List<FilesNode>> contents(
    String folder, {
    Future<void>? abortTrigger,
  }) async {
    _check();
    final items = await children(
      FilesBackupClient(_client),
      folder,
      guard: _check,
      abortTrigger: abortTrigger,
    );
    _check();
    return items;
  }

  /// Stream a managed original without the offline editor's size limit.
  Stream<List<int>> original(
    FilesNode node, {
    Future<void>? abortTrigger,
  }) async* {
    _check();
    if (!node.managed || node.kind != 'file') {
      throw ArgumentError('Expected managed file');
    }
    final stream = await _client.getStream(
      '/api/files/v1/files/${node.id.split(':').last}/content',
      abortTrigger: abortTrigger,
    );
    yield* stream.map((chunk) {
      _check();
      return chunk;
    });
  }

  /// Bind a single Send to the displayed copy and a fresh Home listing.
  /// [current] reads the live account, household and directory on every check.
  ReviewedEdit reviewedEdit({
    required EditConsent approved,
    required EditScope? Function() current,
    required Directory base,
    required UploadStateStore store,
    required Future<LocalEdit?> Function() read,
    required void Function(int) onProgress,
  }) {
    final scope = approved.scope;
    bool active() =>
        _active() &&
        current() == scope &&
        _session?.record.accountKey == scope.account &&
        _session?.tokens.household == scope.household &&
        scope.binding.isNotEmpty &&
        _session!.tokens.hasScope('files:write') &&
        _session.tokens.hasScope('core:write');
    final expected = approved.review;
    return ReviewedEdit(
      client: _client,
      base: base,
      folder: expected.folder,
      document: expected.document,
      active: active,
      store: store,
      read: read,
      onProgress: onProgress,
      destination: approved.destination,
      confirm: (fresh) async => fresh == expected,
    );
  }

  /// Preserve displaced local bytes and return false on unresolved differences.
  Future<CopyResult> receive(
    String folder, {
    required Future<void> Function() prepare,
    required Future<bool> Function(FilesNode, List<int>) install,
    required void Function(int, int) progress,
    Future<void> Function(FilesNode, bool)? observed,
    Future<({int pending, int review})> Function()? inspectLocal,
  }) async {
    if (!(await folders()).any((node) => node.id == folder)) {
      throw const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Folder unavailable',
        status: 404,
      );
    }
    final items = await children(
      FilesBackupClient(_client),
      folder,
      guard: _check,
    );
    _check();
    await prepare();
    var verified = 0, different = 0, skipped = 0;
    // A later hidden document must stop the pass before any replacement.
    // Spill earlier downloads to private temporary storage, one file at a time.
    final eligible = items
        .where((item) => eligibleDocument(item, items))
        .toList();
    skipped = items.length - eligible.length;
    final staging = eligible.length > 1
        ? Directory.systemTemp.createTempSync('stube-check-')
        : null;
    try {
      List<int> bytes = [];
      for (final (index, item) in eligible.indexed) {
        _check();
        bytes = await verifiedDownload(_client, item, active: _active);
        _check();
        if (index + 1 < eligible.length) {
          File('${staging!.path}/$index').writeAsBytesSync(bytes);
        }
      }
      final last = bytes;
      for (final (index, item) in eligible.indexed) {
        _check();
        final data = index + 1 == eligible.length
            ? last
            : File('${staging!.path}/$index').readAsBytesSync();
        if (digest(data) != item.blake3) {
          throw StateError('Staged content changed');
        }
        final matched = await install(item, data);
        _check();
        await observed?.call(item, matched);
        _check();
        if (matched) {
          verified++;
        } else {
          different++;
        }
        progress(verified + different + skipped, items.length);
      }
    } finally {
      staging?.deleteSync(recursive: true);
    }
    _check();
    final counts = await inspectLocal?.call();
    _check();
    final reported = await _report(
      folder,
      (counts?.review ?? different) > 0
          ? 'conflict'
          : skipped > 0 || (counts?.pending ?? 0) > 0
          ? 'pending'
          : 'checked',
    );
    _check();
    return (
      verified: verified,
      different: different,
      skipped: skipped,
      reported: reported,
    );
  }

  /// Forgetting a local binding never depends on server availability.
  Future<bool> disconnected(String folder) => _report(folder, 'disconnected');

  static final _folderId = RegExp(
    r'^stube:files:folder:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$',
  );

  /// Announce this Mac's [pairing] under a preset [label]. A retry after a
  /// restart passes the saved [key], so the server sees one request. Success
  /// confirms receipt only, never permission to transfer.
  Future<void> registerPairing(
    String folder,
    String pairing, {
    required String label,
    required String key,
  }) =>
      _contact(folder, pairing, SyncPairingContactRegister(label: label), key);

  /// Report that this Mac starts a pass. The answer never permits a transfer.
  Future<void> pairingSeen(String folder, String pairing) =>
      _contact(folder, pairing, const SyncPairingContactCheck());

  /// The member's Macs that reported for [folder]. Throws when the server has
  /// no pairing support, so an answer proves that it does.
  Future<List<ReportedPairing>> pairings(String folder) async {
    _check();
    if (!_folderId.hasMatch(folder)) throw const FormatException('Folder');
    final answer = await FilesApi(_client)
        .listSyncPairings(id: folder.split(':').last);
    _check();
    return [
      for (final row in answer.items)
        row.pairingId.length == 36
            ? (
                id: row.pairingId,
                label: row.label,
                state: PairingState._parse(row.state),
              )
            : throw const FormatException('Pairing'),
    ];
  }

  /// The state the server holds for exactly [pairing], read fresh each time.
  Future<PairingState> pairingState(String folder, String pairing) async {
    if (!_active() || !_folderId.hasMatch(folder)) return PairingState.unknown;
    try {
      final row = await FilesApi(_client)
          .getSyncPairing(id: folder.split(':').last, pairing: pairing);
      return _active() && row.pairingId == pairing
          ? PairingState._parse(row.state)
          : PairingState.unknown;
    } on Object {
      return PairingState.unknown;
    }
  }

  /// Acknowledge that this Mac disconnected [pairing], with the saved [key].
  Future<void> pairingStopped(
    String folder,
    String pairing, {
    required String key,
  }) => _contact(folder, pairing, const SyncPairingContactStopped(), key);

  Future<void> _contact(
    String folder,
    String pairing,
    SyncPairingContact event, [
    String? key,
  ]) async {
    _check();
    if (!_folderId.hasMatch(folder)) throw const FormatException('Folder');
    await _client.post<void>(
      '/api/files/v1/folders/${folder.split(':').last}/sync-pairings/$pairing/contact',
      body: event.toJson(),
      idempotencyKey: key,
    );
  }

  Future<bool> _report(String folder, String state) async {
    if (!_active() || !_folderId.hasMatch(folder)) return false;
    try {
      await FilesApi(_client).reportFolderSync(
        id: folder.split(':').last,
        body: FolderObservation(state: state),
      );
      _check();
      return true;
    } on StubeProblem catch (e) {
      if ([401, 403, 404].contains(e.status)) rethrow;
      return false;
    } on Exception {
      return false;
    }
  }
}

/// Refuses requests outside the owner's lifetime, and asks [permit] before each
/// one that moves files. It sits below StubeClient, so retries ask again.
final class ActiveTransport extends http.BaseClient {
  /// Without a [permit] only the lifetime counts.
  ActiveTransport(this.client, this.active, this.permit);

  /// The app's transport.
  final http.Client client;

  /// Whether the account, household and screen are still current.
  final bool Function() active;

  /// Throws unless files may move right now.
  final Future<void> Function()? permit;

  // Everything needs the check except reading metadata and reporting status.
  static bool _movesFiles(http.BaseRequest request) => request.method == 'GET'
      ? request.url.path.endsWith('/content')
      : !RegExp(
          r'^/api/files/v1/folders/[^/]+/(sync-report|sync-pairings/[^/]+/contact)$',
        ).hasMatch(request.url.path);

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (!active()) throw StateError('Stopped');
    final permit = this.permit;
    if (permit != null && _movesFiles(request)) {
      var aborted = false;
      final trigger = request is http.Abortable ? request.abortTrigger : null;
      await Future.any([
        permit(),
        ?trigger?.whenComplete(() => aborted = true),
      ]);
      // The check takes time. Stop pressed meanwhile must win.
      if (aborted) throw http.RequestAbortedException(request.url);
      if (!active()) throw StateError('Stopped');
    }
    return client.send(request);
  }
}

/// Whether a fresh listing still identifies the same direct managed document.
bool sameDocument(
  FilesNode current, {
  required String id,
  required String? parent,
  required String name,
}) =>
    current.managed &&
    current.kind == 'file' &&
    current.id == id &&
    current.parent == parent &&
    current.name == name;

/// A confirmed server snapshot does not settle a later local edit.
bool hasLaterEdit(List<int>? local, String confirmedHash) =>
    local == null || digest(local) != confirmedHash;
