// The other Flutter engine of the app, as an isolate of this process: it takes and gives up an
// account's import ownership, plants what its import leaves on disk, and runs a sign-out pass, on
// command. It answers each command with one string.

import 'dart:io';
import 'dart:isolate';

import 'package:photos/account_selection.dart';
import 'package:photos/import/import_owner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_sign_out.dart';

/// The other engine: an isolate that takes and gives up ownership, and runs a sign-out pass, on
/// command. It answers each command with one string.
Future<void> otherEngineMain(SendPort ready) async {
  final commands = ReceivePort();
  ready.send(commands.sendPort);
  final held = <ImportOwnership>[];
  await for (final message in commands) {
    final command = message as List<Object?>;
    final reply = command.last! as SendPort;
    final durable = Directory(command[1]! as String);
    switch (command[0]) {
      case 'acquire':
        final owned = ImportOwner.tryAcquire(durable);
        if (owned == null) {
          reply.send('busy');
        } else {
          held.add(owned);
          reply.send('acquired');
        }
      case 'release':
        for (final owned in held) {
          owned.release();
        }
        held.clear();
        reply.send('released');
      case 'plant':
        // What another engine's import leaves on disk once it owns the account: the import
        // folder, a queue file and one staged byte.
        final owned = ImportOwner.tryAcquire(durable);
        if (owned == null) {
          reply.send('busy');
        } else {
          held.add(owned);
          Directory('${durable.path}/import/staging/b1')
              .createSync(recursive: true);
          File('${durable.path}/import/queue.sqlite')
              .writeAsStringSync('queue');
          File('${durable.path}/import/staging/b1/file')
              .writeAsStringSync('staged');
          reply.send('planted');
        }
      case 'beginSignOut':
        // The other engine's person signs out: it records the attempt in the shared selection
        // file, under the file's lock, and never takes the account's import ownership.
        try {
          await AccountSelection(
            File(command[2]! as String),
            log: (_) {},
          ).beginSignOut(command[3]! as String, command[4]! as String);
          reply.send('begun');
        } on Object catch (e) {
          reply.send('failed:$e');
        }
      case 'signOut':
        final result = await ImportSignOut(
          durable: durable,
          scope: AccountScope(
            server: command[2]! as String,
            account: command[3]! as String,
          ),
        ).run();
        reply.send(result.state.name);
    }
  }
}

final class OtherEngine {
  OtherEngine._(this.isolate, this._commands);

  final Isolate isolate;
  final SendPort _commands;

  static Future<OtherEngine> start() async {
    final ready = ReceivePort();
    final isolate = await Isolate.spawn(otherEngineMain, ready.sendPort);
    final commands = await ready.first as SendPort;
    ready.close();
    return OtherEngine._(isolate, commands);
  }

  Future<String> call(
    String command,
    Directory durable, [
    List<String>? more,
  ]) async {
    final reply = ReceivePort();
    _commands.send([command, durable.path, ...?more, reply.sendPort]);
    final answer = await reply.first as String;
    reply.close();
    return answer;
  }

  bool _killed = false;

  Future<void> kill() async {
    if (_killed) return;
    _killed = true;
    final exited = ReceivePort();
    isolate.addOnExitListener(exited.sendPort);
    isolate.kill(priority: Isolate.immediate);
    await exited.first;
    exited.close();
  }
}
