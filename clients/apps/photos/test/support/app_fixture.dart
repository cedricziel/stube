import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/app_storage.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

const home = 'https://home.example.org';
const subject = 'stube:identity:account:alex';
const refreshToken = 'refresh-SECRET-1';
const accessToken = 'access-SECRET-1';

/// A keystore in memory that can be made to fail.
class FakeSecrets implements SecretStore {
  final values = <String, String>{};
  bool failReads = false;
  int? failReadOnCall;
  bool failDeletes = false;

  /// How many times a secret was read; a refused start must leave it at zero.
  int reads = 0;

  @override
  Future<String?> read(String key) async {
    reads++;
    if (failReads || reads == failReadOnCall) {
      throw StateError('keystore unavailable');
    }
    return values[key];
  }

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async {
    if (failDeletes) throw StateError('keystore unavailable');
    values.remove(key);
  }
}

/// A server that has validated sign-in configuration, as the registry stores it.
Server serverAt(
  String origin, {
  String name = 'Home',
  String? issuer,
  String? tokenEndpoint,
  String? revocation,
  Map<String, ModuleInfo> modules = const {},
}) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo(name: name, version: '0.1.0', modules: modules),
  metadata: OpenIdMetadata(
    issuer: Uri.parse(issuer ?? origin),
    authorizationEndpoint: Uri.parse('$origin/oauth/authorize'),
    tokenEndpoint: Uri.parse(tokenEndpoint ?? '$origin/oauth/token'),
    jwksUri: Uri.parse('$origin/.well-known/jwks.json'),
    revocationEndpoint: revocation == null ? null : Uri.parse(revocation),
  ),
);

SignInSucceeded signedIn({
  String account = subject,
  String refresh = refreshToken,
  String sid = 'session-1',
  String name = 'Alex',
  Duration lifetime = const Duration(hours: 1),
}) => SignInSucceeded(
  tokens: TokenSet(
    accessToken: accessToken,
    refreshToken: refresh,
    expiresAt: DateTime.now().add(lifetime),
    scopes: const ['openid'],
  ),
  account: SignedInAccount(
    subject: account,
    sessionId: sid,
    name: name,
    household: 'stube:identity:household:h1',
  ),
);

/// A phone's app folder in a temp directory, standing for an earlier run.
class Phone {
  Phone._(this.support);

  static Future<Phone> create() async =>
      Phone._(await Directory.systemTemp.createTemp('stube-photos-app'));

  final Directory support;
  final secrets = FakeSecrets();

  /// The app's folder: the server list lives directly in it.
  Directory get root =>
      Directory('${support.path}/${AppStorage.directoryName}');

  /// What a granted `AppStorage` hands to `AccountSessions`.
  Directory get accounts =>
      Directory('${root.path}/${AppStorage.accountsDirectoryName}');

  AccountSessions sessions({
    Duration lock = const Duration(seconds: 5),
    http.Client? tokenClient,
  }) => AccountSessions(
    base: accounts,
    secrets: secrets,
    hooks: const AccountSignOutHooks.none(),
    httpClient:
        tokenClient ?? MockClient((_) async => http.Response('{}', 404)),
    adoptLockTimeout: lock,
    restoreLockTimeout: lock,
    storageLockTimeout: lock,
  );

  /// Saves [servers] as the servers file and signs [account] in to the first.
  Future<AccountSession?> seed({
    List<Server>? servers,
    bool signIn = true,
    SignInSucceeded? account,
  }) async {
    final list = servers ?? [serverAt(home)];
    await accounts.create(recursive: true);
    await FileServerStorage(File('${root.path}/servers.json')).save(list);
    if (!signIn) {
      return null;
    }
    final result = await sessions().adopt(
      serverAt(home),
      account ?? signedIn(),
    );
    return (result as SessionAdopted).session;
  }

  String secretKeyOf(String account) =>
      refreshTokenKey(accountKeyFor(Uri.parse(home), account));

  File get accountsFile => File('${accounts.path}/accounts.json');

  /// The selection file next to the accounts file.
  File get accountsSelectionFile => File('${accounts.path}/selection.json');

  /// Files under the app folder with their contents, to see what an app start wrote.
  ///
  /// The app may still be saving: a `.part` file listed here can be renamed before it is read.
  /// The folder is then listed again, so the result never lacks the file it was renamed to.
  Map<String, String> files() {
    for (var triesLeft = 20; ; triesLeft--) {
      try {
        return {
          if (root.existsSync())
            for (final e in root.listSync(recursive: true))
              if (e is File)
                e.path.substring(root.path.length): e.readAsStringSync(),
        };
      } on PathNotFoundException {
        if (triesLeft == 0) rethrow;
      }
    }
  }

  Future<void> dispose() => support.delete(recursive: true);

  Future<AppStorage> open() =>
      openPhotosStorage(supportDirectory: () async => support);
}

/// A server that answers nothing: the app start must not need the network.
http.Client silentNetwork() => MockClient((_) async => http.Response('', 404));

/// Sets the platform for this test and puts it back before the framework checks that a test left
/// its debug variables alone.
void platform(TargetPlatform value) {
  debugDefaultTargetPlatformOverride = value;
  addTearDown(() => debugDefaultTargetPlatformOverride = null);
}

/// Real file and lock I/O does not run under the test clock; run it outside.
Future<T> real<T>(WidgetTester tester, Future<T> Function() action) async =>
    (await tester.runAsync(action)) as T;

const _settleRounds = 80;
const _settleFor = Duration(seconds: 30);

/// Lets what a tap or the start does in real I/O finish, one short real wait at a time, until
/// [done] holds; by default until nothing is loading. It gives up quietly, but only after
/// [_settleRounds] rounds AND [_settleFor] of real time: rounds alone end too early for the real
/// I/O of a busy machine.
Future<void> settle(WidgetTester tester, {bool Function()? done}) async {
  bool finished() =>
      done?.call() ?? find.byType(StubeLoading).evaluate().isEmpty;
  final clock = Stopwatch()..start();
  for (var i = 0; i < _settleRounds || clock.elapsed < _settleFor; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
    if (finished()) {
      await tester.pump(const Duration(milliseconds: 400));
      return;
    }
  }
}

/// Like [settle], but a wait on a real signal that fails loudly: it keeps waiting, in real time,
/// for [done] and, if [timeout] passes first, fails naming [what] it waited for, never returns
/// quietly with the signal missing.
Future<void> settleOrFail(
  WidgetTester tester, {
  required bool Function() done,
  required String what,
  Duration timeout = const Duration(seconds: 10),
}) async {
  final clock = Stopwatch()..start();
  while (!done()) {
    if (clock.elapsed > timeout) {
      fail('timed out after ${timeout.inSeconds} s waiting for $what');
    }
    // File and database work started by the app resumes one step for each turn here, and a backup
    // takes well over a hundred. A frame is slow on a loaded machine: take several steps for each.
    for (var step = 0; step < 8 && !done(); step++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 3)),
      );
      await tester.idle();
    }
    await tester.pump(const Duration(milliseconds: 50));
  }
  await tester.pump(const Duration(milliseconds: 400));
}

/// Lets real I/O and whatever waits on it run for a while, as a person waits for a save.
Future<void> elapse(WidgetTester tester) async {
  for (var i = 0; i < 12; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
  }
}

/// A quiet notice reads once, in a live region: exactly one semantics node says [said], and that
/// node is a live region. The caller keeps semantics on (`tester.ensureSemantics()`).
void expectLiveNotice(WidgetTester tester, String said) {
  final nodes = <SemanticsNode>[];
  void walk(SemanticsNode node) {
    if (node.label == said) {
      nodes.add(node);
    }
    node.visitChildren((child) {
      walk(child);
      return true;
    });
  }

  walk(
    tester.binding.renderViews.first.owner!.semanticsOwner!.rootSemanticsNode!,
  );
  expect(nodes, hasLength(1), reason: 'one node says "$said"');
  expect(
    nodes.single.getSemanticsData().flagsCollection.isLiveRegion,
    isTrue,
    reason: '"$said" is a live region',
  );
}

/// A saved server whose sign-in setup could not be confirmed: its address and name, no metadata.
Server uncheckedServer(String origin) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo(name: 'Home', version: '0.1.0', modules: const {}),
);

/// An iPhone whose Runner counts the backup-exclusion checks it is asked for and answers
/// [answer]; [gate] holds an answer back.
class ExclusionRunner {
  int checks = 0;
  bool answer = false;
  Completer<void>? gate;

  /// Installs the Runner for this test; undone before the framework checks the test's variables.
  void install() {
    checks = 0;
    answer = false;
    gate = null;
    platform(TargetPlatform.iOS);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(appStorageChannel, (call) async {
      checks++;
      await gate?.future;
      return answer;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(appStorageChannel, null),
    );
  }
}

/// Goes on from a first launch's welcome to the address form.
Future<void> passWelcome(WidgetTester tester) async {
  final connect = find.text('Connect to your Stube');
  await settleOrFail(
    tester,
    done: () => connect.evaluate().isNotEmpty,
    what: 'the welcome',
  );
  await tester.tap(connect);
  await tester.pumpAndSettle();
}
