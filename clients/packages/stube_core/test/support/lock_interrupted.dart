// Creates the lock at the path in the first argument, prints `created` before
// its owner is written, and stays there until the process is killed. Run by
// lock_file_test.dart as a separate process.
import 'dart:io';

import 'package:stube_core/stube_core.dart';

Future<void> main(List<String> args) => LockFile.acquire(
  File(args.first),
  timeout: const Duration(seconds: 5),
  writeContent: (file, content) async {
    stdout.writeln('created');
    await stdout.flush();
    await Future<void>.delayed(const Duration(minutes: 5));
  },
);
