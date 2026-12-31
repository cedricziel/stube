import 'dart:async';
import 'dart:isolate';

import 'package:drift/drift.dart';
import 'package:drift/isolate.dart';

import 'backup_ledger.dart';

/// The executor of one ledger, made on the ledger's own isolate. [dispose] runs there once the
/// executor is closed.
typedef LedgerExecutor = ({QueryExecutor executor, void Function()? dispose});

/// Opens the ledger of [scope] with SQLite on an isolate of its own, so that no statement and no
/// commit runs on the caller's isolate. [open] runs there and what it throws is thrown here.
///
/// The isolate serves this one ledger. [BackupLedger.close] returns once it has ended and the
/// file is closed. When the caller's isolate ends without closing, as a headless engine does,
/// the isolate rolls back what was open, closes the file and ends too.
Future<BackupLedger> openLedgerOnItsIsolate(
  Future<LedgerExecutor> Function() open,
  AccountScope scope,
) async {
  final messages = ReceivePort('backup ledger');
  final first = Completer<Object?>();
  final ended = Completer<void>();
  messages.listen((message) {
    if (!first.isCompleted) first.complete(message);
    // The exit notice.
    if (message == null) {
      ended.complete();
      messages.close();
    }
  });
  try {
    await Isolate.spawn(
      _serve,
      (open, messages.sendPort),
      onExit: messages.sendPort,
      // A stray error must not end the isolate under a waiting request.
      errorsAreFatal: false,
      debugName: 'backup-ledger',
    );
  } on Object {
    messages.close();
    rethrow;
  }
  switch (await first.future) {
    case final SendPort server:
      final connection = await DriftIsolate.fromConnectPort(
        server,
        serialize: false,
      ).connect(singleClientMode: true);
      try {
        return await BackupLedger.open(
          connection,
          scope,
          released: ended.future,
        );
      } on Object {
        // The refused ledger closed the connection, which ends the isolate.
        await ended.future;
        rethrow;
      }
    case (final Object error, final StackTrace stack):
      Error.throwWithStackTrace(error, stack);
    default:
      throw const LedgerReadFailed(causeType: 'IsolateExit');
  }
}

Future<void> _serve(
  (Future<LedgerExecutor> Function(), SendPort) message,
) async {
  final (open, caller) = message;
  try {
    final opened = await open();
    caller.send(
      DriftIsolate.inCurrent(
        () => opened.executor,
        killIsolateWhenDone: true,
        shutdownAfterLastDisconnect: true,
        beforeShutdown: opened.dispose,
      ).connectPort,
    );
  } on Object catch (error, stack) {
    caller.send((error, stack));
  }
}
