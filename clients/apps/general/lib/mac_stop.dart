import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';

import 'mac_enrollment.dart';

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

  /// Whether files may move for [binding]. Enrolled bindings stay blocked
  /// until each transfer has its own live check.
  bool permits(Map<String, String> binding) {
    try {
      return enrollment.read(binding) == null;
    } on StateError {
      return false;
    }
  }

  /// Save the intent to stop [binding]. Null when it has no usable pairing
  /// record, so there is nothing to acknowledge after a local disconnect.
  MacPairing? begin(Map<String, String> binding) {
    try {
      if (enrollment.read(binding) == null) return null;
    } on StateError {
      return null;
    }
    enrollment.beginStop(binding);
    return enrollment.read(binding);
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
        if (draft.folder != binding['folder'] ||
            base.path !=
                '${directory.path}/${digest(utf8.encode(draft.document.id))}') {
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
    if (pairing != null &&
        !const [
          StopStage.preserved,
          StopStage.detached,
        ].contains(enrollment.reload(pairing).stage)) {
      throw StateError('Drafts are not preserved');
    }
    final current = await _native();
    if (current != null && current['name'] == binding['name']) {
      final id = pairing?.id ?? binding['pairing'];
      if (current['folder'] != binding['folder'] ||
          current['identity'] != binding['identity'] ||
          current['pairing'] != id) {
        throw StateError('Another binding');
      }
      await _channel.invokeMethod<bool>('stop', {
        'scope': _scope,
        'folder': binding['folder'],
        'destination': binding['name'],
        'identity': binding['identity'],
        'pairing': id,
      });
      if ((await _native())?['name'] == binding['name']) {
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
  Future<void> acknowledge(MacPairing pairing, DesktopFolder source) async {
    const wait = Duration(seconds: 15);
    final folder = pairing.binding['folder']!;
    await enrollment.settle(
      pairing,
      (request) => source
          .registerPairing(
            folder,
            request.id,
            label: request.label.name,
            key: request.key,
          )
          .timeout(wait),
    );
    await enrollment.acknowledge(
      pairing,
      (key) =>
          source.pairingStopped(folder, pairing.id, key: key).timeout(wait),
    );
  }

  /// Whether a recorded stop still needs work.
  bool get waiting => enrollment.stopping().pending.isNotEmpty;

  /// Resume every recorded stop, whether or not a binding remains. One that
  /// cannot finish keeps its record and never holds back another. Returns
  /// whether there was any, so the caller reads the native binding again.
  Future<bool> drain(
    DesktopFolder source, {
    required bool Function() active,
  }) async {
    final pending = enrollment.stopping().pending;
    for (final pairing in pending) {
      if (!active()) break;
      try {
        await preserve(pairing.binding, pairing, active: active);
        if (!active()) break;
        await detach(pairing.binding, pairing);
        await acknowledge(pairing, source);
      } on Object {
        // Retried from its last proven step on the next signal.
      }
    }
    return pending.isNotEmpty;
  }

  Future<Map<String, String>?> _native() =>
      _channel.invokeMapMethod<String, String>('current', {'scope': _scope});
}
