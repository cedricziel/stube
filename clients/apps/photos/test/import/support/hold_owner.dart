// Run as its own OS process by import_owner_test.dart: takes the account's owner, says so, and
// holds it until its stdin closes or it is killed.
import 'dart:io';

import 'package:photos/import/import_owner.dart';

Future<void> main(List<String> args) async {
  final owned = ImportOwner.tryAcquire(Directory(args.single));
  stdout.writeln(owned == null ? 'busy' : 'held');
  await stdout.flush();
  if (owned == null) return;
  await stdin.drain<void>();
  owned.release();
}
