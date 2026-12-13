import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:stube_core/stube_core.dart';

/// Which account the app opens, and which server the person chose to follow but has not signed in
/// to yet. Neither is a secret: this is a key and an origin.
@immutable
class Selection {
  /// Creates a selection.
  const Selection({this.account, this.pendingServer});

  /// Nothing chosen: the app falls back to its default order.
  static const none = Selection();

  /// The account key the app opens, when it still works.
  final String? account;

  /// The canonical origin of a server the person chose to follow and has not signed in to.
  final String? pendingServer;

  @override
  bool operator ==(Object other) =>
      other is Selection &&
      other.account == account &&
      other.pendingServer == pendingServer;

  @override
  int get hashCode => Object.hash(account, pendingServer);
}

/// A selection could not be saved. It carries no path and no cause, so it is safe to log.
class SelectionWriteException implements Exception {
  /// Creates the failure.
  const SelectionWriteException();

  @override
  String toString() => 'SelectionWriteException';
}

/// The selection file cannot be read right now, so a change would have to guess what it holds
/// and could overwrite a saved account. Nothing was written. It carries no path or cause.
class SelectionUnavailable implements Exception {
  /// Creates the failure.
  const SelectionUnavailable();

  @override
  String toString() => 'SelectionUnavailable';
}

/// Whether [value] is a canonical origin: an http(s) address with a host and nothing after it,
/// spelled as [canonicalOrigin] spells it.
bool isCanonicalOrigin(String value) {
  final uri = Uri.tryParse(value);
  if (uri == null ||
      !(uri.scheme == 'http' || uri.scheme == 'https') ||
      uri.host.isEmpty) {
    return false;
  }
  return canonicalOrigin(uri).toString() == value;
}

/// Writes [contents] to [file] through a uniquely named temporary file next to it that is flushed
/// and renamed over it; a failure removes the temporary file and leaves [file] as it was.
///
/// This mirrors stube_core's `writeFileAtomically`, which the package does not export; promoting
/// it is a separate follow-up in the SDK.
Future<void> writeSelectionFile(File file, String contents) async {
  final random = Random.secure();
  final suffix = [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
  final temp = File('${file.path}.$suffix.tmp');
  var renamed = false;
  try {
    final handle = await temp.open(mode: FileMode.writeOnly);
    try {
      await handle.writeString(contents);
      await handle.flush();
    } finally {
      await handle.close();
    }
    await temp.rename(file.path);
    renamed = true;
  } finally {
    if (!renamed && await temp.exists()) {
      await temp.delete();
    }
  }
}

/// The selection file in the granted accounts folder.
///
/// It exists only over a granted folder: the app builds it from the grant, so a refused grant
/// never reads or writes it. Every read and every change runs in one queue, in call order, and a
/// change is a function of the state when its turn comes, never of the state when it was asked
/// for. The state in memory changes only after a write succeeded. A file that cannot be used
/// reads as nothing chosen, and each cause is logged once as a code with no path or value in it.
class AccountSelection {
  /// Creates the store over [file]; [log] takes a code and is called once per code. A test passes
  /// [writeFile] to make a write fail or to watch it, and [readFile] to make a read fail.
  AccountSelection(
    this.file, {
    void Function(String code)? log,
    Future<void> Function(File file, String contents)? writeFile,
    Future<String> Function(File file)? readFile,
  }) : _log = log ?? ((code) => debugPrint('photos.selection:$code')),
       _writeFile = writeFile ?? writeSelectionFile,
       _readFile = readFile ?? ((file) => file.readAsString());

  /// The selection file.
  final File file;

  final void Function(String code) _log;
  final Future<void> Function(File file, String contents) _writeFile;
  final Future<String> Function(File file) _readFile;
  final _logged = <String>{};
  Future<void> _queue = Future<void>.value();
  var _loaded = false;
  Selection _current = Selection.none;

  /// Reports whether a later change can safely preserve the stored choice.
  Future<bool> ensureReadable() => load().then((_) => _loaded);

  /// What was last read or written in this run.
  Selection get current => _current;

  void _note(String code) {
    if (_logged.add(code)) {
      try {
        _log(code);
      } on Object {
        // A logger that fails must never stop the selection from being read or changed.
      }
    }
  }

  Future<T> _enqueue<T>(Future<T> Function() run) {
    final result = _queue.then((_) => run());
    _queue = result.then((_) {}, onError: (_) {});
    return result;
  }

  /// Reads the file once every earlier change is written. A missing file is nothing chosen; an
  /// unusable one is the same, said once in the log.
  Future<Selection> load() => _enqueue(_read);

  /// A missing or invalid file is read, as nothing chosen, and may be written over. A file that
  /// could not be read at all (an I/O error) is not: the store stays not loaded, so a change
  /// reads it again first and is refused while it still cannot be read.
  Future<Selection> _read() async {
    final String text;
    try {
      text = await _readFile(file);
    } on PathNotFoundException {
      _loaded = true;
      return _current = Selection.none;
    } on FormatException {
      _loaded = true;
      _note('selection_invalid');
      return _current = Selection.none;
    } on Object {
      _loaded = false;
      _note('selection_unreadable');
      return _current = Selection.none;
    }
    _loaded = true;
    final Object? decoded;
    try {
      decoded = jsonDecode(text);
    } on FormatException {
      _note('selection_invalid');
      return _current = Selection.none;
    }
    if (decoded is! Map<String, dynamic>) {
      _note('selection_invalid');
      return _current = Selection.none;
    }
    return _current = Selection(
      account: _field(decoded['account'], 'selection_account_invalid', (v) {
        return v.trim().isNotEmpty;
      }),
      pendingServer: _field(
        decoded['pendingServer'],
        'selection_pending_invalid',
        isCanonicalOrigin,
      ),
    );
  }

  String? _field(Object? value, String code, bool Function(String) valid) {
    if (value == null) {
      return null;
    }
    if (value is String && valid(value)) {
      return value;
    }
    _note(code);
    return null;
  }

  /// Opens [accountKey] from now on and ends any pending server: the person signed in. An empty
  /// key is refused with an [ArgumentError] and nothing is written.
  Future<void> select(String accountKey) {
    if (accountKey.trim().isEmpty) {
      return Future<void>.error(ArgumentError('An account key is needed.'));
    }
    return _change((_) => Selection(account: accountKey));
  }

  /// Remembers the server [origin] the person chose to follow, leaving the selected account. A
  /// value that is not a canonical origin is refused with an [ArgumentError] and nothing is
  /// written.
  Future<void> followPending(String origin) {
    if (!isCanonicalOrigin(origin)) {
      return Future<void>.error(ArgumentError('A canonical origin is needed.'));
    }
    return _change((s) => Selection(account: s.account, pendingServer: origin));
  }

  /// Forgets a pending server, leaving the selected account as it is.
  Future<void> dropPending() => _change((s) => Selection(account: s.account));

  /// Applies [transform] to the state when its turn comes, loading the file first when it has not
  /// been read yet, and writes the result.
  Future<void> _change(Selection Function(Selection latest) transform) {
    return _enqueue(() async {
      if (!_loaded) {
        await _read();
        if (!_loaded) {
          throw const SelectionUnavailable();
        }
      }
      final next = transform(_current);
      try {
        await _writeFile(
          file,
          jsonEncode(<String, String?>{
            'account': next.account,
            'pendingServer': next.pendingServer,
          }),
        );
      } on Object {
        throw const SelectionWriteException();
      }
      _current = next;
    });
  }

  /// Notes that a stored selection could not be used, once.
  void noteUnusable(String code) => _note(code);
}
