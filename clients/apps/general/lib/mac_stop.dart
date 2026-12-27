import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/stube_core.dart' show StubeProblem;

import 'mac_enrollment.dart';

/// [blocked] without a pairing means that its record is damaged or unreadable.
/// Neither means an ordinary folder.
typedef PairingStatus = ({MacPairing? pairing, bool blocked});

/// Disconnects one Mac folder without losing an unsent draft, and finishes a
/// disconnect that Hub could not complete before it closed.
///
/// Call under MacFolder's per-account and household lock. [begin] is the
/// exception: it is synchronous, so the intent is saved before any waiting.
final class MacStop {
  /// [scope] is the same account and household digest as the native channel.
  MacStop({
    required this._storage,
    required this._scope,
    required this._documents,
  }) : enrollment = MacEnrollment(_storage, _scope);

  final Directory _storage;
  final String _scope;
  final Future<Directory> Function() _documents;

  /// Private pairing records of this account and household.
  final MacEnrollment enrollment;
  static const _channel = MethodChannel('dev.stube.general/offline');

  /// Unsent drafts of exactly one [binding].
  static Directory drafts(
    Directory storage,
    String scope,
    Map<String, String> binding,
  ) {
    final key = digest(
      utf8.encode(
        jsonEncode([
          scope,
          binding['folder'],
          binding['name'],
          binding['identity'],
        ]),
      ),
    );
    return Directory('${storage.path}/edit-$key');
  }

  /// Private staging of one document's unsent draft.
  static Directory draft(
    Directory storage,
    String scope,
    Map<String, String> binding,
    String document,
  ) => Directory(
    '${drafts(storage, scope, binding).path}/${digest(utf8.encode(document))}',
  );

  /// What this Mac knows about [binding] without asking the server.
  PairingStatus status(Map<String, String> binding) {
    try {
      final pairing = enrollment.read(binding);
      return (pairing: pairing, blocked: pairing?.stopRequested ?? false);
    } on StateError {
      return (pairing: null, blocked: true);
    } on FileSystemException {
      return (pairing: null, blocked: true);
    }
  }

  /// Whether nothing on this Mac forbids moving files for [binding]. An
  /// enrolled binding also needs [permit] before every step.
  bool permits(Map<String, String> binding) => !status(binding).blocked;

  /// The usable pairing of [binding], or null for an ordinary folder.
  MacPairing? _unstopped(Map<String, String> binding) {
    final (:pairing, :blocked) = status(binding);
    if (blocked) throw const TransferBlocked();
    return pairing;
  }

  /// Macs already set up for this folder. Offer enrollment only after this
  /// answered, because an enrolled folder cannot sync without the server.
  Future<List<ReportedPairing>> others(
    Map<String, String> binding,
    DesktopFolder source,
  ) => source.pairings(binding['folder']!).timeout(_wait);

  /// Save the intent to stop [binding]. Null when it was never enrolled or its
  /// record is damaged, so there is nothing to acknowledge. A record that
  /// cannot be read right now throws, because a retry can still report it.
  MacPairing? begin(Map<String, String> binding) {
    if (status(binding) case (pairing: null, blocked: false)) return null;
    try {
      return enrollment.beginStop(binding);
    } on StateError {
      return null;
    }
  }

  /// Announce the start of a pass over [binding]. Throws when the server cannot
  /// be told, and never registers a confirmed pairing again.
  Future<void> contact(
    Map<String, String> binding,
    DesktopFolder source,
  ) async {
    final pairing = _unstopped(binding);
    if (pairing == null) return;
    await _register(pairing, source);
    await source.pairingSeen(binding['folder']!, pairing.id).timeout(_wait);
    // An empty folder asks for nothing else, and must not look synced.
    await permit(binding, source);
  }

  /// Throws unless the server confirms this exact pairing right now. An
  /// ordinary folder never asks. A stop asked for on another device is recorded
  /// here, so no later answer can resume this pairing.
  Future<void> permit(
    Map<String, String>? binding,
    DesktopFolder source,
  ) async {
    if (binding == null) throw const TransferBlocked();
    final pairing = _unstopped(binding);
    if (pairing == null) return;
    if (pairing.registration != null) throw const TransferBlocked();
    final state = await source
        .pairingState(binding['folder']!, pairing.id)
        .timeout(_wait, onTimeout: () => PairingState.unknown);
    if (state == PairingState.stopRequested || state == PairingState.stopped) {
      try {
        enrollment.beginStop(binding);
      } on Object {
        // Not recorded, so the next check asks the server again.
      }
      throw const TransferBlocked();
    }
    // Stop can begin on this Mac while the server answers.
    if (state != PairingState.reported || !permits(binding)) {
      throw const TransferBlocked();
    }
  }

  /// Export every unsent draft of [binding], or throw and leave it paired.
  Future<void> preserve(
    Map<String, String> binding,
    MacPairing? pairing, {
    required bool Function() active,
  }) async {
    final directory = drafts(_storage, _scope, binding);
    if (directory.existsSync()) {
      for (final base
          in directory.listSync(followLinks: false).whereType<Directory>()) {
        if (!active()) throw StateError('Stopped');
        final draft = await OfflineDraft.restore(base);
        if (draft == null) continue;
        final expected = MacStop.draft(
          _storage,
          _scope,
          binding,
          draft.document.id,
        );
        if (draft.folder != binding['folder'] || base.path != expected.path) {
          throw const FormatException('Unexpected draft');
        }
        final documents = await _documents();
        if (!active()) throw StateError('Stopped');
        await draft.recover(documents);
      }
    }
    if (pairing != null) enrollment.advance(pairing, StopStage.preserved);
  }

  /// Remove exactly [binding], never its replacement, and forget its history.
  Future<void> detach(Map<String, String> binding, MacPairing? pairing) async {
    if (pairing != null) {
      final stage = enrollment.reload(pairing).stage;
      if (stage == null || stage == StopStage.requested) {
        throw StateError('Drafts are not preserved');
      }
    }
    final native = await current();
    if (native != null && native['name'] == binding['name']) {
      // An opt-in that stopped halfway has a record but no native mark.
      final id = pairing == null || native['pairing'] == null
          ? binding['pairing']
          : pairing.id;
      if (native['folder'] != binding['folder'] ||
          native['identity'] != binding['identity'] ||
          native['pairing'] != id) {
        throw StateError('Another binding');
      }
      await _channel.invokeMethod<bool>('stop', {
        'scope': _scope,
        'folder': binding['folder'],
        'destination': binding['name'],
        'identity': binding['identity'],
        'pairing': id,
      });
      if ((await current())?['name'] == binding['name']) {
        throw StateError('Still paired');
      }
    }
    try {
      MacJournal.open(
        _storage,
        _scope,
        binding['folder']!,
        binding['name']!,
        binding['identity']!,
      ).forget();
    } on Object {
      // Stopping must still work when local history is damaged.
    }
    if (pairing != null) enrollment.advance(pairing, StopStage.detached);
  }

  /// Settle an uncertain registration, then report the finished disconnect.
  /// The exact folder must still be gone: preferences can return after a crash.
  Future<void> acknowledge(MacPairing pairing, DesktopFolder source) async {
    if ((await current())?['name'] == pairing.binding['name']) {
      throw StateError('Still paired');
    }
    await _register(pairing, source);
    await enrollment.acknowledge(
      pairing,
      (key) => source
          .pairingStopped(pairing.binding['folder']!, pairing.id, key: key)
          .timeout(_wait),
    );
  }

  /// Tell the folder's shared status that this Mac left. True when it arrived.
  Future<bool> disconnected(
    Map<String, String> binding,
    DesktopFolder source,
  ) => source.disconnected(binding['folder']!).timeout(_wait);

  static const _wait = Duration(seconds: 15);
  Future<void> _register(MacPairing pairing, DesktopFolder source) =>
      enrollment.settle(
        pairing,
        (request) => source
            .registerPairing(
              request.folder,
              request.id,
              label: request.label.name,
              key: request.key,
            )
            .timeout(_wait),
      );

  /// Whether a recorded stop still needs work.
  bool get waiting => enrollment.stopping().pending.isNotEmpty;

  /// Finish the local part of every recorded stop, whether or not a binding
  /// remains. One that cannot finish never holds back another. Returns whether
  /// there was any, so the caller reads the native binding again.
  Future<bool> resume({required bool Function() active}) async {
    if (!enrollment.exists) return false;
    enrollment.beginOrphans(await current());
    final pending = enrollment.stopping().pending;
    for (final pairing in pending) {
      if (!active()) break;
      try {
        await preserve(pairing.binding, pairing, active: active);
        if (!active()) break;
        await detach(pairing.binding, pairing);
      } on Object {
        // Retried from its last proven step on the next signal.
      }
    }
    return pending.isNotEmpty;
  }

  /// Report every finished disconnect. Call after showing what is still
  /// paired: a stalled server must not hide the local Stop.
  Future<void> report(
    DesktopFolder source, {
    required bool Function() active,
  }) async {
    for (final pairing in enrollment.stopping().pending) {
      if (!active()) return;
      if (pairing.stage != StopStage.detached) continue;
      try {
        await acknowledge(pairing, source);
      } on StubeProblem {
        // Refused for this pairing alone. Keep its record for the next signal.
      } on StateError {
        // Not disconnected after all, or a changed record.
      } on FileSystemException {
        // This record alone. The server may well have answered.
      } on Exception {
        // Unreachable. The others would only wait for the same server.
        return;
      }
    }
  }

  /// The paired folder on this Mac, if any.
  Future<Map<String, String>?> current() =>
      _channel.invokeMapMethod<String, String>('current', {'scope': _scope});
}
