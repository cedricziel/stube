/// One foreground attempt for a previously verified desktop document.
library;

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:stube_api/stube_api.dart' show StubeClient;

import 'desktop_folder.dart';
import 'mac_journal.dart';
import 'offline_draft.dart';
import 'stube_core.dart';
import 'upload.dart';

/// The native reader returns null for an unsafe or unstable entry.
typedef LocalEdit = ({String name, String identity, Uint8List bytes});

/// Consent covers only these exact bytes and this destination.
typedef EditReview = ({
  String folder,
  VerifiedDocument document,
  String identity,
  String hash,
});

/// The signed-in server account, household and native directory identity.
typedef EditScope = ({String account, String household, String binding});

/// The complete decision displayed before a single foreground attempt.
typedef EditConsent = ({
  EditScope scope,
  String destination,
  EditReview review,
});

/// A failed or ambiguous response does not imply publication.
enum EditOutcome {
  /// Both the local and freshly read remote document match.
  verified,

  /// The remote snapshot was confirmed but a newer local edit remains.
  laterEdit,

  /// A change of identity, content or location needs another review.
  review,

  /// Transfer was denied, interrupted, declined or stopped.
  retained,

  /// The server had no room. [ReviewedEdit.fullScope] says whose.
  noSpace,
}

/// The owner serializes attempts per binding and retains the draft until
/// verified history is saved or the unsent snapshot is recovered on stop.
final class ReviewedEdit {
  /// [_base] is private to one account, household and binding.
  /// [active] must cover that lifetime and the current attempt. Call [stop]
  /// when it ends to abort in-flight transfers. Scope [store] to the account.
  ReviewedEdit({
    required this._client,
    required this._base,
    required this._folder,
    required this._document,
    required bool Function() active,
    required this._read,
    required this._confirm,
    required this._store,
    this._onProgress,
    required this._destination,
  }) : _isCurrent = active;

  final StubeClient _client;
  final Directory _base;
  final String _folder;
  final String _destination;
  final VerifiedDocument _document;
  final bool Function() _isCurrent;
  final Future<LocalEdit?> Function() _read;
  final Future<bool> Function(EditReview) _confirm;
  final UploadStateStore _store;
  final void Function(int)? _onProgress;
  final _stopped = Completer<void>();

  (OfflineDraft, FilesNode)? _verified;

  /// Which storage the last attempt found full: one of [knownQuotaScopes], or
  /// null when the server did not say.
  String? get fullScope => _fullScope;
  String? _fullScope;

  /// Save the observed version before retiring this exact draft.
  Future<void> commitTo(MacJournal journal) async {
    final (draft, node) = _verified!;
    if (!_active()) return;
    journal.record(node, true);
    await draft.finish();
  }

  bool _active() => !_stopped.isCompleted && _isCurrent();

  /// Permanently cancel this controller without deleting the pending draft.
  void stop() {
    if (!_stopped.isCompleted) _stopped.complete();
  }

  // The transport can take time to close, especially while connecting.
  Future<T?> _untilStopped<T>(Future<T> request) =>
      Future.any<T?>([request, _stopped.future.then((_) => null)]);

  Future<LocalEdit?> _snapshot() async {
    if (!_active()) return null;
    final item = await _read();
    if (!_active() ||
        item == null ||
        item.identity.isEmpty ||
        item.name != _document.name ||
        !safeName(item.name) ||
        item.bytes.length > 16 * 1024 * 1024) {
      return null;
    }
    return item;
  }

  Future<bool> _unchanged(EditReview review) async {
    final item = await _snapshot();
    return item != null &&
        item.identity == review.identity &&
        digest(item.bytes) == review.hash;
  }

  Future<bool> _approved(EditReview review) async {
    if (!await _confirm(review) || !_active()) return false;
    if (!safeName(_destination)) return false;
    final listing = await choices(
      _client,
      abortTrigger: _stopped.future,
      guard: () {
        if (!_active()) throw const HttpException('Review stopped');
      },
    );
    final folder = listing.where((node) => node.id == _folder).singleOrNull;
    return _active() && folder?.name == _destination;
  }

  /// A retry uses fresh local consent, fresh Files metadata and a new check.
  Future<EditOutcome> attempt({
    Future<Directory> Function()? recovery,
    bool resolvingConflict = false,
  }) async {
    _fullScope = null;
    try {
      var pending = await OfflineDraft.restore(_base);
      final superseded =
          resolvingConflict &&
          pending != null &&
          pending.document.id == _document.id &&
          pending.document.name == _document.name &&
          pending.document.version < _document.version;
      if (pending != null &&
          (pending.folder != _folder ||
              !superseded && pending.document != _document)) {
        return EditOutcome.review;
      }
      final local = await _snapshot();
      if (local == null) return EditOutcome.review;
      final files = FilesBackupClient(_client);
      final node = await _untilStopped(
        files.getNode(_document.id, abortTrigger: _stopped.future),
      );
      if (node == null || !_active()) return EditOutcome.retained;
      if (!sameDocument(
        node,
        id: _document.id,
        parent: _folder,
        name: _document.name,
      )) {
        return EditOutcome.review;
      }
      if (pending != null && !superseded) {
        final outcome = await _observed(pending, node, local.identity);
        if (outcome != null) return outcome;
      }
      if (node.contentVersion != _document.version ||
          node.blake3 != _document.hash) {
        return EditOutcome.review;
      }
      final hash = digest(local.bytes);
      if (hash == _document.hash) {
        return EditOutcome.review;
      }
      final review = (
        folder: _folder,
        document: _document,
        identity: local.identity,
        hash: hash,
      );
      if (!_active() || await _untilStopped(_approved(review)) != true) {
        return EditOutcome.retained;
      }
      if (!await _unchanged(review) || !_active()) return EditOutcome.review;
      if (pending != null && (superseded || !pending.matches(local.bytes))) {
        if (recovery == null) return EditOutcome.review;
        final directory = await recovery();
        if (!_active()) return EditOutcome.retained;
        await pending.recover(directory);
        pending = null;
        if (!await _unchanged(review) || !_active()) return EditOutcome.review;
      }
      final draft =
          pending ??
          await OfflineDraft.stage(_base, _folder, _document, local.bytes);
      var sent = false;
      var full = false;
      final allowed = await draft.withApproval(
        _client,
        active: _active,
        abortTrigger: _stopped.future,
        send: (bytes) async {
          if (!await _unchanged(review) ||
              !_active() ||
              digest(bytes) != review.hash) {
            return;
          }
          final result =
              await ResumableUploader(
                client: _client,
                store: _store,
                retryInterrupted: false,
              ).upload(
                itemKey: draft.key,
                blake3: review.hash,
                size: bytes.length,
                source: _ReviewedSource(
                  bytes,
                  () async => await _unchanged(review) && _active(),
                ),
                cancel: _stopped.future,
                onProgress: _onProgress,
              );
          sent = result is UploadCompleted || result is UploadAlreadyPresent;
          if (result case UploadServerFailure(status: 507, :final scope)) {
            full = true;
            _fullScope = scope;
          }
        },
      );
      if (full && _active()) return EditOutcome.noSpace;
      if (!allowed || !sent || !_active()) return EditOutcome.retained;
      if (!await _unchanged(review) || !_active()) return EditOutcome.review;
      final body = utf8.encode(draft.body);
      final response = await _untilStopped(
        _client.send(
          'PUT',
          draft.path,
          headers: {
            'content-type': 'application/json',
            'if-match': draft.match,
            'idempotency-key': jsonEncode(draft.key),
          },
          body: Stream.value(body),
          contentLength: body.length,
          abortTrigger: _stopped.future,
        ),
      );
      if (response?.statusCode == 507) {
        _fullScope = _scopeOf(response!.body);
        return _active() ? EditOutcome.noSpace : EditOutcome.retained;
      }
      if (!_active() || response?.statusCode != 200) {
        return EditOutcome.retained;
      }
      final fresh = await _untilStopped(
        files.getNode(_document.id, abortTrigger: _stopped.future),
      );
      if (fresh == null || !_active()) return EditOutcome.retained;
      return await _observed(draft, fresh, review.identity) ??
          EditOutcome.review;
    } on Exception {
      return EditOutcome.retained;
    }
  }

  // A 507 stays one when its problem document cannot be read.
  String? _scopeOf(String body) {
    try {
      final problem = jsonDecode(body);
      final scope = problem is Map ? problem['scope'] : null;
      return knownQuotaScopes.contains(scope) ? scope as String : null;
    } on Exception {
      return null;
    }
  }

  Future<EditOutcome?> _observed(
    OfflineDraft draft,
    FilesNode node,
    String identity,
  ) async {
    final live = await _snapshot();
    if (!_active() || live == null || live.identity != identity) {
      return EditOutcome.review;
    }
    final decision = draft.reconcile(node, live.bytes);
    if (decision == DraftDecision.confirmed ||
        decision == DraftDecision.laterEdit) {
      _verified = (draft, node);
    }
    return switch (decision) {
      DraftDecision.confirmed => EditOutcome.verified,
      DraftDecision.laterEdit => EditOutcome.laterEdit,
      DraftDecision.retry => null,
      DraftDecision.review => EditOutcome.review,
    };
  }
}

// Session creation or a resumed HEAD can outlive the approved local entry.
final class _ReviewedSource implements UploadSource {
  _ReviewedSource(this.bytes, this.current);

  final Uint8List bytes;
  final Future<bool> Function() current;

  @override
  Stream<List<int>> open(int offset, int length) async* {
    if (!await current()) throw const FormatException();
    yield Uint8List.sublistView(bytes, offset, offset + length);
  }
}
