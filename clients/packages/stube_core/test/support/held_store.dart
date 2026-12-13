import 'dart:async';

import 'package:stube_core/upload.dart';

/// A store whose operations can be held (`load`, `save-key`, `save-path`, `clear`): a held
/// one is entered, tells so and waits for its gate, then does its work.
class HeldStore extends InMemoryUploadStateStore {
  /// The operations that wait for [release].
  final held = <String>{};

  /// The operations that throw.
  final failing = <String>{};

  /// Every operation entered, in order.
  final entered = <String>[];

  /// What to do when an operation is entered, and when it has done its work.
  final onEnter = <String, void Function()>{};
  final onDone = <String, void Function()>{};

  final _gates = <String, Completer<void>>{};

  Future<void> _enter(String op) async {
    entered.add(op);
    onEnter[op]?.call();
    if (held.contains(op)) await (_gates[op] ??= Completer<void>()).future;
    if (failing.contains(op)) throw StateError('store down');
  }

  /// Lets the held [op] go on, and stops holding it.
  void release(String op) {
    held.remove(op);
    (_gates[op] ??= Completer<void>()).complete();
    _gates.remove(op);
  }

  @override
  Future<UploadState?> load(String itemKey) async {
    await _enter('load');
    final state = await super.load(itemKey);
    onDone['load']?.call();
    return state;
  }

  @override
  Future<void> save(String itemKey, UploadState state) async {
    final op = state.uploadPath == null ? 'save-key' : 'save-path';
    await _enter(op);
    await super.save(itemKey, state);
    onDone[op]?.call();
  }

  @override
  Future<void> clear(String itemKey) async {
    await _enter('clear');
    await super.clear(itemKey);
    onDone['clear']?.call();
  }
}
