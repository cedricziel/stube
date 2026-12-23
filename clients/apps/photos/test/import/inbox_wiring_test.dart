// What the iPhone Share extension confirmed is taken up through `ImportSession.open` and nowhere
// else (photos-share-import 5.4): after the account's sign-out cleanup, for this account only,
// kept across an authentication failure, deleted with an explicit sign-out. Real queue file, real
// staged copies and a real inbox folder; the "extension" is a helper that writes its files.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/inbox_takeover.dart';
import 'package:photos/import/share_snapshot_feed.dart' show shareSignInId;
import 'package:photos/import/staging_area.dart' show StagingArea;
import 'package:photos/sign_out_import_hook.dart';
import 'package:photos/sign_out_ledger.dart';
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;

import 'composition_support.dart' show CompositionWire, compSession;
import 'share_intake_support.dart' show FakeBridge;

void main() {
  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late Directory phoneGroup;
  late ShareInbox inbox;
  late AccountScope scope;
  late FakeBridge bridge;
  late CompositionWire wire;
  late AccountSelection ledger;
  late List<ImportSession> made;
  var household = 'h1';
  var batches = 0;

  ImportSession make({bool withInbox = true}) {
    final s = ImportSession(
      session: session,
      durable: durable,
      scope: scope,
      stamp: () => ImportSessionStamp(
        scope: scope,
        household: household,
        tokenGeneration: 3,
        aclEpoch: 0,
      ),
      bridge: bridge,
      httpClient: wire,
      conditions: () async =>
          DeviceConditions(network: NetworkState(link: NetworkLink.wifi)),
      freeSpace: (_) async => 1 << 40,
      onAuthenticationFailure: (_) async {},
      ledger: ledger,
      photosModuleOn: (_) => true,
      inbox: withInbox ? () async => inbox : null,
      stopWait: const Duration(milliseconds: 200),
      conditionsEvery: const Duration(milliseconds: 20),
      watchEvery: const Duration(milliseconds: 10),
      newBatchId: () => 'b${++batches}',
    );
    made.add(s);
    return s;
  }

  setUp(() async {
    final m = await compSession((_) async => throw StateError('no refresh'));
    session = m.$1;
    scratch = m.$2;
    durable = Directory('${scratch.path}/durable');
    phoneGroup = Directory.systemTemp.createTempSync('group-');
    inbox = ShareInbox(Directory('${phoneGroup.path}/share-inbox'));
    ledger = AccountSelection(File('${scratch.path}/selection.json'));
    scope = backupScopeFor(session.record.server, session.record.accountId);
    bridge = FakeBridge();
    wire = CompositionWire();
    made = [];
    household = 'h1';
    batches = 0;
  });

  tearDown(() async {
    for (final s in made) {
      await s.end();
    }
    await bridge.dispose();
    for (final d in [scratch, phoneGroup]) {
      Process.runSync('chmod', ['-R', 'u+rwx', d.path]);
      await d.delete(recursive: true);
    }
  });

  String key() => session.record.accountKey;
  String origin() => canonicalOrigin(session.record.server).toString();

  // A batch as the extension leaves it once the person confirmed it (see the take-over tests for
  // the format), in [for_]'s folder of the inbox.
  Directory put(
    String id, {
    AccountScope? forAccount,
    String signIn = 'sign-in-1',
    String householdId = 'h1',
  }) {
    final owner = forAccount ?? scope;
    final directory = Directory('${inbox.accountDirectory(owner).path}/$id')
      ..createSync(recursive: true);
    File('${directory.path}/i0').writeAsBytesSync(List.filled(40, 0x5a));
    File('${directory.path}/manifest.json').writeAsStringSync(
      jsonEncode({
        'v': 1,
        'batch_id': id,
        'owner':
            '${StagingArea.keyOf(owner.server)}/${StagingArea.keyOf(owner.account)}',
        'phase': 'confirmed',
        'created_at': 1798027200000,
        'confirmed_at': 1798027260000,
        'household_id': householdId,
        'items': [
          {
            'id': 'i0',
            'display_name': 'IMG_1.heic',
            'group_id': null,
            'media_type': 'image/heic',
            'part': 'single',
            'size': 40,
          },
        ],
        'origin': 'share-extension',
        'sign_in': signIn,
        'choices': {
          'ack': null,
          'album': null,
          'cellular': false,
          'role': null,
        },
      }),
    );
    return directory;
  }

  // The app has shared once, so the account has its landing folder and a queue.
  Future<void> shareedBefore() async {
    final previous = make(withInbox: false);
    await previous.open();
    await previous.queue!.recordLandingFolder(
      owner: scope,
      householdId: household,
      folderId: wire.folder,
      name: 'Shared to Stube',
      now: DateTime.now().toUtc(),
    );
    await previous.end();
  }

  Future<SignOutRecoveryAttempt> attempted(
    SignOutCause cause, {
    String? endedSignIn,
    bool cleaned = false,
  }) async {
    final a = await ledger.beginSignOut(
      key(),
      origin(),
      cause: cause,
      endedSignIn: endedSignIn,
    );
    await ledger.updateSignOutStatus(
      a,
      SignOutRecoveryStatus.completed,
      importCleaned: cleaned,
      covered: cleaned ? await ledger.openEntries(key()) : const {},
    );
    return a;
  }

  Future<List<String>> batchesInQueue() async => [
    for (final b in await made.last.queue!.batches()) b.id,
  ];

  int sends() => [
    for (final r in wire.log)
      if (r.method != 'GET') r,
  ].length;

  test(
    'a_confirmed_inbox_batch_is_taken_up_and_sent_when_the_import_opens',
    () async {
      await shareedBefore();
      final from = put('batch-1');

      final comp = (await make().open())!;
      await comp.engine.whenIdle();

      expect(from.existsSync(), isFalse);
      expect(await batchesInQueue(), ['batch-1']);
      expect(wire.upload.uploadCount, 1);
    },
  );

  test('inbox_batch_survives_an_authentication_failure_and_is_adopted_when_the_same_account_signs_in_again', () async {
    await shareedBefore();
    await attempted(SignOutCause.authFailure);
    final from = put('batch-1', signIn: 'the-expired-sign-in');

    expect(
      await make().open(),
      isNull,
      reason: 'the account waits for its sign-in',
    );
    expect(from.existsSync(), isTrue, reason: 'nothing deleted, nothing taken');
    expect(sends(), 0);

    await ledger.selectAfterSignIn(key());
    final comp = (await make().open())!;
    await comp.engine.whenIdle();

    expect(from.existsSync(), isFalse);
    expect(await batchesInQueue(), ['batch-1']);
    expect(wire.upload.uploadCount, 1);
  });

  test(
    'inbox_batch_of_an_explicitly_ended_sign_in_is_deleted_and_never_adopted',
    () async {
      await shareedBefore();
      await attempted(
        SignOutCause.explicit,
        endedSignIn: shareSignInId('ended')!,
        cleaned: true,
      );
      await ledger.selectAfterSignIn(key());
      final stray = put('batch-1', signIn: shareSignInId('ended')!);
      final fresh = put('batch-2', signIn: shareSignInId('current')!);

      final comp = (await make().open())!;
      await comp.engine.whenIdle();

      expect(stray.existsSync(), isFalse);
      expect(fresh.existsSync(), isFalse);
      expect(await batchesInQueue(), ['batch-2']);
      expect(wire.upload.uploadCount, 1);
    },
  );

  test(
    'inbox_batch_is_never_adopted_for_another_account_or_household',
    () async {
      await shareedBefore();
      const other = AccountScope(
        server: 'https://home.example',
        account: 'bob',
      );
      final theirs = put('batch-1', forAccount: other);
      final elsewhere = put('batch-2', householdId: 'h2');

      final comp = (await make().open())!;
      await comp.engine.whenIdle();

      expect(
        theirs.existsSync(),
        isTrue,
        reason: "another account's folder is never looked at",
      );
      expect(sends(), 0, reason: 'the other household is parked, not sent');
      expect(await batchesInQueue(), ['batch-2']);
      expect(
        elsewhere.existsSync(),
        isFalse,
        reason: 'moved in, and parked there',
      );
    },
  );

  test('explicit_sign_out_deletes_the_accounts_inbox_directory_and_repeats_when_it_fails', () async {
    await shareedBefore();
    await attempted(SignOutCause.explicit);
    final other = const AccountScope(
      server: 'https://home.example',
      account: 'bob',
    );
    put('batch-1');
    final bobs = put('batch-2', forAccount: other);
    // A folder that cannot be changed: the account's directory cannot be removed from it.
    final serverFolder = inbox.accountDirectory(scope).parent;
    expect(Process.runSync('chmod', ['555', serverFolder.path]).exitCode, 0);

    expect(await make().open(), isNull, reason: 'the cleanup is still owed');
    expect(inbox.accountDirectory(scope).existsSync(), isTrue);
    expect(sends(), 0);

    expect(Process.runSync('chmod', ['755', serverFolder.path]).exitCode, 0);
    final comp = (await make().open())!;
    await comp.engine.whenIdle();

    expect(inbox.accountDirectory(scope).existsSync(), isFalse);
    expect(
      bobs.existsSync(),
      isTrue,
      reason: "only this account's folder goes",
    );
    expect(await batchesInQueue(), isEmpty);
    expect(sends(), 0, reason: 'nothing of the old sign-in was sent');
  });

  test(
    'the_sign_out_hook_deletes_the_inbox_and_keeps_it_owed_while_it_cannot',
    () async {
      await shareedBefore();
      put('batch-1');
      final serverFolder = inbox.accountDirectory(scope).parent;
      final runs = SignOutRuns();
      final hook = SignOutImportHook(
        runs: runs,
        selection: ledger,
        inbox: () async => inbox,
      );
      Future<bool> signOut() async {
        final attempt = await ledger.beginSignOut(key(), origin());
        final run = SignOutRun(session, attempt);
        runs.register(run);
        await hook.cleanup(
          account: session.record,
          durable: durable,
          scope: scope,
        );
        runs.finish(run);
        return run.importCleaned;
      }

      Process.runSync('chmod', ['555', serverFolder.path]);
      expect(await signOut(), isFalse, reason: 'the extension still holds it');
      Process.runSync('chmod', ['755', serverFolder.path]);

      expect(await signOut(), isTrue);
      expect(inbox.accountDirectory(scope).existsSync(), isFalse);
    },
  );

  test('the_ledger_remembers_the_ended_sign_in_of_the_latest_explicit_attempt_only', () async {
    await attempted(
      SignOutCause.explicit,
      endedSignIn: 'ended-hash',
      cleaned: true,
    );
    Future<Set<String>> ended() async => (await AccountSelection(
      File('${scratch.path}/selection.json'),
    ).read(key(), hasData: true)).endedSignIns;

    expect(await ended(), {'ended-hash'}, reason: 'also once acknowledged');

    await attempted(SignOutCause.authFailure, endedSignIn: 'expired-hash');
    expect(await ended(), isEmpty, reason: 'only an explicit attempt speaks');
  });

  test('an_inbox_folder_that_cannot_be_listed_does_not_keep_a_confirmed_share_from_being_taken', () async {
    await shareedBefore();
    final from = put('batch-1');
    final pending = Directory('${inbox.root.path}/pending')
      ..createSync(recursive: true);
    Process.runSync('chmod', ['000', pending.path]);

    final comp = (await make().open())!;
    await comp.engine.whenIdle();

    expect(from.existsSync(), isFalse);
    expect(wire.upload.uploadCount, 1);
  });

  test('a_session_without_an_inbox_leaves_everything_as_it_is', () async {
    await shareedBefore();
    final from = put('batch-1');

    final comp = (await make(withInbox: false).open())!;
    await comp.engine.whenIdle();

    expect(from.existsSync(), isTrue);
    expect(await batchesInQueue(), isEmpty);
  });

  test(
    'resumeInbox_takes_up_a_share_confirmed_after_the_import_was_made',
    () async {
      await shareedBefore();
      final s = make();
      final comp = (await s.open())!;
      final from = put('batch-1');

      await s.resumeInbox();
      await comp.engine.whenIdle();

      expect(from.existsSync(), isFalse);
      expect(wire.upload.uploadCount, 1);
    },
  );
}
