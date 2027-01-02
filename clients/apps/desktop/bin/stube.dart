import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_desktop/stube.dart';

export 'package:stube_desktop/stube.dart';

Future<void> _command(Pair pair, List<String> args) async {
  if (args.length == 2) {
    final both = args[1] == 'both';
    stdout.writeln(
      both
          ? 'Send all eligible local documents and folders, including existing unpaired files, and receive all Files documents? Copies remain after disconnect. Type include to confirm.'
          : 'Receive new documents and subfolders, and send edits to those documents? Copies remain after disconnect. Type include to confirm.',
    );
    if (stdin.readLineSync() != 'include') return;
    if (both) {
      pair.includeAdditions();
    } else {
      pair.includeTree();
    }
  }
  if (args.length == 3) {
    final name = args.last;
    if (args[1] == 'compare') {
      final copy = await pair.compare(name);
      stdout.writeln(
        'Files draft saved at ${jsonEncode(copy.path)}. Edit your local copy, then run publish with the same name.',
      );
    } else {
      final status = await pair.confirm(name);
      stdout.writeln(status ?? 'Verified');
    }
    return;
  }
  if (pair.folder != null) {
    pair.status();
    await _watch(pair);
    return;
  }
  final folders = await choices(pair.client);
  stdout.writeln('Home folders available for offline use');
  for (final (index, folder) in folders.indexed) {
    stdout.writeln('${index + 1}. ${jsonEncode(folder.name)}');
  }
  if (folders.isEmpty) return;
  stdout.writeln(
    'Local copies remain after disconnect or loss of access. Only existing documents up to 16 MiB. Subfolders, external storage, hidden and ambiguous names excluded. Enter a folder number to confirm.',
  );
  final selection = int.tryParse(stdin.readLineSync() ?? '');
  if (selection == null || selection < 1 || selection > folders.length) return;
  await pair.start(folders[selection - 1].id);
  await _watch(pair);
}

Future<void> _watch(Pair pair) async {
  stdout.writeln(
    'Checking every 30 seconds. Ctrl+C stops. Run again with disconnect to forget this folder.',
  );
  while (true) {
    await watchOnce(pair);
    await Future<void>.delayed(const Duration(seconds: 30));
  }
}

/// One watcher pass. Retry temporary failures while retaining the pairing.
Future<void> watchOnce(Pair pair) async {
  try {
    await pair.check();
  } on Object catch (error) {
    if (!transientSyncFailure(error)) {
      if (error is StubeProblem) {
        stdout.writeln(
          'Access or folder changed. Stopped. Local drafts remain.',
        );
      }
      rethrow;
    }
    final full = spaceWords(error);
    stdout.writeln(
      full != null
          ? '$full Edits stay on this computer. Will retry.'
          : error is StubeProblem
          ? 'Server unavailable. Will retry.'
          : 'Offline. Edits pending. Will retry.',
    );
  }
}

/// Starts a foreground Linux session.
Future<void> main(List<String> args) async {
  if (!Platform.isLinux ||
      !(args.length == 1 ||
          args.length == 2 && ['tree', 'both'].contains(args[1]) ||
          args.length == 3 && ['compare', 'publish'].contains(args[1]))) {
    stderr.writeln('On Linux run dart run bin/stube.dart https://your-server');
    exitCode = 64;
    return;
  }
  final (locks, lock) = await lockHome();
  final transport = http.Client();
  try {
    if (args.first == 'disconnect') {
      _disconnect(locks);
      return;
    }
    if (args.first == 'reset-login') {
      final cache = File('${locks.path}/clients.json');
      if (cache.existsSync()) cache.deleteSync();
      stdout.writeln(
        'Browser registrations reset. Run again with the server address.',
      );
      return;
    }
    await _command(await signIn(args.first, transport, locks), args);
  } on StateError catch (e) {
    stderr.writeln(e.message);
    exitCode = 1;
  } catch (_) {
    stderr.writeln(
      'Stopped. Check the HTTPS address, connection and Files access, then sign in again. For a rebuilt server run with reset-login.',
    );
    exitCode = 1;
  } finally {
    transport.close();
    await lock.release();
  }
}

void _disconnect(Directory home) {
  final journal = File('${home.path}/pair.json');
  if (!journal.existsSync()) return;
  stdout.writeln(
    'Both copies stay. Queued drafts are saved in Unsent- folders under ~/.stube-linux and will no longer be sent. Type disconnect to confirm.',
  );
  if (stdin.readLineSync() == 'disconnect') Pair.disconnect(home);
}
