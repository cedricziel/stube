import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart' show StubeProblem;

/// The only descriptions that can leave the Mac.
enum MacLabel {
  /// Home Mac.
  home,

  /// Work Mac.
  work,

  /// Travel Mac.
  travel,

  /// Shared Mac.
  shared,

  /// Other Mac.
  other;

  /// The words a member sees.
  String get title => switch (this) {
    home => 'Home Mac',
    work => 'Work Mac',
    travel => 'Travel Mac',
    shared => 'Shared Mac',
    other => 'Other Mac',
  };
}

/// The last proven step of a stop. A restart resumes at the next one.
enum StopStage {
  /// Transfers are blocked. Unsent drafts can still be private to Hub.
  requested,

  /// Every unsent draft is in Documents.
  preserved,

  /// The native binding is gone, so the acknowledgement is due.
  detached,

  /// The server confirmed the stop. The record stays, so preferences that
  /// return after a crash cannot make this folder look like an ordinary one.
  acknowledged,
}

/// A retry sends only these fields, never the local directory or account.
typedef MacRegistration = ({
  String folder,
  String id,
  MacLabel label,
  String key,
});

/// Private state retained independently of the native binding after Stop.
final class MacPairing {
  MacPairing._(
    this.binding,
    this.id,
    this.label,
    this._key,
    this._registered,
    this.acknowledgementKey,
    this.stage,
  );

  /// Original folder, destination and directory identity.
  final Map<String, String> binding;

  /// Full pairing ID, including on retries.
  final String id;

  /// The preset chosen at opt-in, retained after confirmation.
  final MacLabel label;
  final String _key;
  final bool _registered;

  /// A local stop has begun. Never resume transfers for this pairing.
  bool get stopRequested => acknowledgementKey != null;

  /// Reserved on local Stop. Use only after verified detach and registration.
  final String? acknowledgementKey;

  /// Null until a stop begins.
  final StopStage? stage;

  /// The code that other devices show for this pairing.
  String get code => pairingCode(id);

  /// Absent once the original registration has been confirmed.
  MacRegistration? get registration => _registered
      ? null
      : (folder: binding['folder']!, id: id, label: label, key: _key);
}

/// Call under MacFolder's per-account and household lock.
final class MacEnrollment {
  /// [scope] is the same account and household digest as the native channel.
  MacEnrollment(Directory storage, this.scope)
    : _directory = Directory('${storage.path}/pairings-${_hash(scope)}');

  /// Native binding namespace.
  final String scope;
  final Directory _directory;
  static const _channel = MethodChannel('dev.stube.general/offline');
  static String _hash(String data) => digest(utf8.encode(data));
  static StateError _blocked() => StateError('Mac enrollment needs recovery');

  /// Whether this account and household ever enrolled a folder here.
  bool get exists => _directory.existsSync();

  // The destination is newly allocated by native create. A changed folder or
  // directory inode at the same destination must hit the old record and fail.
  File _file(String name) => File('${_directory.path}/${_hash(name)}.json');

  /// Only a binding without either half of enrollment is legacy.
  MacPairing? read(Map<String, String> native) {
    final name = native['name'];
    if (name == null || name.isEmpty) throw _blocked();
    final file = _file(name);
    if (FileSystemEntity.typeSync(file.path, followLinks: false) ==
            FileSystemEntityType.notFound &&
        !native.containsKey('controlled') &&
        !native.containsKey('pairing')) {
      return null;
    }
    final saved = _load(file);
    if (native['controlled'] != '1' ||
        saved.id != native['pairing'] ||
        saved.binding.entries.any((e) => native[e.key] != e.value)) {
      throw _blocked();
    }
    return saved;
  }

  /// Persist intent first. A failed native mark leaves a blocked partial opt-in.
  Future<MacPairing> enroll(Map<String, String> native, MacLabel label) async {
    if (read(native) != null) throw _blocked();
    final binding = Map<String, String>.unmodifiable({
      for (final key in ['folder', 'name', 'identity'])
        key: native[key] ?? (throw _blocked()),
    });
    if (binding.values.any((v) => v.isEmpty)) throw _blocked();
    final saved = MacPairing._(
      binding,
      _uuid(),
      label,
      _uuid(),
      false,
      null,
      null,
    );
    _save(saved);
    final marked = await _channel.invokeMapMethod<String, String>(
      'markControlled',
      {
        'scope': scope,
        'folder': binding['folder'],
        'destination': binding['name'],
        'identity': binding['identity'],
        'pairing': saved.id,
      },
    );
    if (marked == null || marked['pairing'] != saved.id) throw _blocked();
    return read(marked) ?? (throw _blocked());
  }

  /// Preserve the original registration before local recovery or offline detach.
  /// The record alone decides, because opt-in saves it before the native mark
  /// and a stop can arrive in between.
  MacPairing beginStop(Map<String, String> native) {
    final saved = _load(_file(native['name'] ?? (throw _blocked())));
    if (saved.binding.entries.any((e) => native[e.key] != e.value) ||
        (native['pairing'] ?? saved.id) != saved.id) {
      throw _blocked();
    }
    return _begin(saved);
  }

  MacPairing _begin(MacPairing saved) {
    if (!saved.stopRequested) _save(saved, stage: StopStage.requested);
    return reload(saved);
  }

  /// An intact record can outlive its folder when Stop could not use it.
  /// That folder is already disconnected, so the server still has to hear.
  void beginOrphans(Map<String, String>? native) {
    for (final saved in _records().valid) {
      if (saved.binding['name'] == native?['name']) continue;
      try {
        _begin(saved);
      } on FileSystemException {
        // Retried on the next signal. The current folder stays usable.
      }
    }
  }

  /// Record a step after verifying it. A stage never moves back.
  void advance(MacPairing saved, StopStage stage) {
    final value = reload(saved);
    final proven = value.stage ?? (throw _blocked());
    if (stage.index > proven.index) _save(value, stage: stage);
  }

  /// Report a finished disconnect once. Only the server's answer settles it,
  /// so an unconfirmed report keeps its original key.
  Future<void> acknowledge(
    MacPairing saved,
    Future<void> Function(String key) send,
  ) async {
    final value = reload(saved);
    // The folder can return after a crash and be stopped again.
    if (value.stage == StopStage.acknowledged) return;
    if (value.stage != StopStage.detached || value.registration != null) {
      throw _blocked();
    }
    try {
      await send(value.acknowledgementKey!);
    } on StubeProblem catch (problem) {
      _renewAfter(problem, saved);
      rethrow;
    }
    _save(reload(saved), stage: StopStage.acknowledged);
  }

  /// The durable state of this exact pairing.
  MacPairing reload(MacPairing saved) {
    final value = _load(_file(saved.binding['name']!));
    if (value.id != saved.id) throw _blocked();
    return value;
  }

  static const _hiddenMarker = 'hidden-stop';

  /// The newest valid record, unless damaged history, an unreadable or invalid
  /// marker, or an ordinary stop after it hides the row.
  MacPairing? newest() {
    final (:valid, :needsRecovery) = _records();
    if (needsRecovery > 0 || valid.isEmpty) return null;
    final hidden = _hidden();
    final newest = valid.reduce((a, b) => a.id.compareTo(b.id) >= 0 ? a : b);
    if (hidden != null && newest.id.compareTo(hidden) <= 0) return null;
    return newest;
  }

  String? _hidden() {
    final file = File('${_directory.path}/$_hiddenMarker');
    final type = FileSystemEntity.typeSync(file.path, followLinks: false);
    if (type == FileSystemEntityType.notFound) return null;
    if (type != FileSystemEntityType.file) throw _blocked();
    final value = file.readAsStringSync();
    if (!_valid.hasMatch(value)) throw _blocked();
    return value;
  }

  /// Hide the newest valid record and older records because an ordinary folder
  /// stopped without a pairing record. Writes only a marker older apps ignore.
  void hideNewest() {
    final valid = _records().valid;
    if (valid.isEmpty) return;
    final newest = valid.reduce((a, b) => a.id.compareTo(b.id) >= 0 ? a : b);
    final String? hidden;
    try {
      hidden = _hidden();
    } on Object {
      return;
    }
    if (hidden != null && hidden.compareTo(newest.id) >= 0) return;
    File('${_directory.path}/$_hiddenMarker.tmp')
      ..writeAsStringSync(newest.id, flush: true)
      ..renameSync(File('${_directory.path}/$_hiddenMarker').path);
  }

  /// Count damaged records separately so unrelated stops can still drain.
  /// A pending stop alone never proves detach.
  ({List<MacPairing> pending, int needsRecovery}) stopping() {
    final (:valid, :needsRecovery) = _records();
    return (
      pending: [
        for (final saved in valid)
          if (saved.stopRequested && saved.stage != StopStage.acknowledged)
            saved,
      ],
      needsRecovery: needsRecovery,
    );
  }

  ({List<MacPairing> valid, int needsRecovery}) _records() {
    final valid = <MacPairing>[];
    var needsRecovery = 0;
    if (_directory.existsSync()) {
      for (final file
          in _directory.listSync(followLinks: false).whereType<File>()) {
        if (!file.path.endsWith('.json')) continue;
        try {
          valid.add(_load(file));
        } on StateError {
          needsRecovery++;
        } on FileSystemException {
          needsRecovery++;
        }
      }
    }
    return (valid: valid, needsRecovery: needsRecovery);
  }

  /// Resolve uncertain delivery before acknowledgement. A successful response
  /// settles registration only, never permission to transfer or proof of stop.
  Future<void> settle(
    MacPairing saved,
    Future<void> Function(MacRegistration) send,
  ) async {
    var value = reload(saved);
    if (value.registration == null) return;
    if (!value.stopRequested) {
      final native = await _channel.invokeMapMethod<String, String>('current', {
        'scope': scope,
      });
      if (native == null || read(native)?.id != saved.id) throw _blocked();
      // Preferences can outlive a directory renamed or replaced in Finder.
      await _channel.invokeMethod<void>('verify', {
        'scope': scope,
        'folder': value.binding['folder'],
        'destination': value.binding['name'],
      });
      value = reload(saved);
    }
    final request = value.registration;
    if (request == null) return;
    try {
      await send(request);
    } on StubeProblem catch (problem) {
      _renewAfter(problem, saved);
      rethrow;
    }
    _save(reload(saved), registered: true);
  }

  // The server replays a definitive refusal under the same key for a day, even
  // after access returns. Repeating either request leaves the same state, so a
  // new key is safe even if an earlier attempt arrived. A lost reply, a server
  // error or a request still running keeps the key.
  void _renewAfter(StubeProblem problem, MacPairing saved) {
    if (problem.status < 400 || problem.status >= 500) return;
    if (problem.status == 409) return;
    try {
      _save(reload(saved), renew: true);
    } on FileSystemException {
      // The old key stays valid. A full disk must not hide the refusal.
    }
  }

  /// [renew] replaces the key of the one request that is due.
  void _save(
    MacPairing value, {
    bool registered = false,
    StopStage? stage,
    bool renew = false,
  }) {
    final data = jsonEncode([
      scope,
      value.binding,
      value.id,
      value.label.name,
      renew && !value._registered ? _uuid() : value._key,
      registered || value._registered,
      renew && value._registered
          ? _uuid()
          : value.acknowledgementKey ?? (stage == null ? null : _uuid()),
      (stage ?? value.stage)?.name,
    ]);
    final file = _file(value.binding['name']!);
    _directory.createSync(recursive: true);
    File('${file.path}.tmp')
      ..writeAsStringSync(jsonEncode([data, _hash(data)]), flush: true)
      ..renameSync(file.path);
  }

  MacPairing _load(File file) {
    try {
      if (jsonDecode(file.readAsStringSync())
          case [final String data, final String checksum]
          when checksum == _hash(data)) {
        if (jsonDecode(data)
            case [
              final String owner,
              {
                'folder': final String folder,
                'name': final String name,
                'identity': final String identity,
              },
              final String id,
              final String label,
              final String key,
              final bool registered,
              final String? ack,
              final String? stage,
            ]
            when owner == scope &&
                _file(name).path == file.path &&
                _valid.hasMatch(id) &&
                _valid.hasMatch(key) &&
                (ack == null) == (stage == null) &&
                (ack == null || (ack != key && _valid.hasMatch(ack))) &&
                folder.isNotEmpty &&
                identity.isNotEmpty) {
          return MacPairing._(
            Map.unmodifiable({
              'name': name,
              'folder': folder,
              'identity': identity,
            }),
            id,
            MacLabel.values.byName(label),
            key,
            registered,
            ack,
            stage == null ? null : StopStage.values.byName(stage),
          );
        }
      }
    } on PathNotFoundException {
      throw _blocked();
    } on FormatException {
      throw _blocked();
    } on ArgumentError {
      throw _blocked();
    }
    throw _blocked();
  }

  static final _valid = RegExp(
    r'^[a-f0-9]{8}-[a-f0-9]{4}-7[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$',
  );

  static String _uuid() {
    final random = Random.secure();
    String hex(int n) =>
        List.generate(n, (_) => random.nextInt(16).toRadixString(16)).join();
    final time = DateTime.now().millisecondsSinceEpoch
        .toRadixString(16)
        .padLeft(12, '0');
    final variant = (8 + random.nextInt(4)).toRadixString(16);
    return '${time.substring(0, 8)}-${time.substring(8)}-7${hex(3)}-$variant${hex(3)}-${hex(12)}';
  }
}
