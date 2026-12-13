import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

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

/// The selection file in the granted accounts folder.
///
/// It exists only over a granted folder: the app builds it from the grant, so a refused grant
/// never reads or writes it. Writes go to a temporary file that is renamed over the real one, one
/// at a time. A file that cannot be read or does not hold a selection reads as [Selection.none],
/// and each cause is logged once as a code with no path or value in it.
class AccountSelection {
  /// Creates the store over [file]; [log] takes a code and is called once per code.
  AccountSelection(this.file, {void Function(String code)? log})
    : _log = log ?? ((code) => debugPrint('photos.selection:$code'));

  /// The selection file.
  final File file;

  final void Function(String code) _log;
  final _logged = <String>{};
  Future<void> _writes = Future<void>.value();
  Selection _current = Selection.none;

  /// What was last read or written in this run.
  Selection get current => _current;

  void _note(String code) {
    if (_logged.add(code)) {
      _log(code);
    }
  }

  /// Reads the file. A missing file is nothing chosen; an unreadable or invalid one is the same,
  /// said once in the log.
  Future<Selection> load() async {
    try {
      if (!await file.exists()) {
        return _current = Selection.none;
      }
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is! Map<String, dynamic>) {
        throw const FormatException();
      }
      final account = decoded['account'];
      final pending = decoded['pendingServer'];
      if ((account != null && account is! String) ||
          (pending != null && pending is! String)) {
        throw const FormatException();
      }
      return _current = Selection(
        account: account as String?,
        pendingServer: pending as String?,
      );
    } on FormatException {
      _note('selection_invalid');
    } on Object {
      _note('selection_unreadable');
    }
    return _current = Selection.none;
  }

  /// Opens [accountKey] from now on and ends any pending server: the person signed in.
  Future<void> select(String accountKey) =>
      _write(Selection(account: accountKey));

  /// Forgets a pending server, leaving the selected account as it is.
  Future<void> dropPending() => _write(Selection(account: _current.account));

  Future<void> _write(Selection next) {
    final done = _writes.then((_) async {
      final temp = File('${file.path}.tmp');
      await temp.writeAsString(
        jsonEncode(<String, String?>{
          'account': next.account,
          'pendingServer': next.pendingServer,
        }),
        flush: true,
      );
      await temp.rename(file.path);
      _current = next;
    });
    _writes = done.then((_) {}, onError: (_) {});
    return done;
  }

  /// Notes that a stored selection could not be used, once.
  void noteUnusable(String code) => _note(code);
}
