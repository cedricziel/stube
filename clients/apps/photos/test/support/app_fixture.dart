import 'dart:async';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/app_storage.dart';
import 'package:stube_core/stube_core.dart';

const home = 'https://home.example.org';
const subject = 'stube:identity:account:alex';
const refreshToken = 'refresh-SECRET-1';
const accessToken = 'access-SECRET-1';

/// A keystore in memory that can be made to fail.
class FakeSecrets implements SecretStore {
  final values = <String, String>{};
  bool failReads = false;

  /// How many times a secret was read; a refused start must leave it at zero.
  int reads = 0;

  @override
  Future<String?> read(String key) async {
    reads++;
    if (failReads) {
      throw StateError('keystore unavailable');
    }
    return values[key];
  }

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

/// A server that has validated sign-in configuration, as the registry stores it.
Server serverAt(
  String origin, {
  String name = 'Home',
  String? issuer,
  String? tokenEndpoint,
  String? revocation,
}) => Server(
  origin: Uri.parse(origin),
  info: ServerInfo(name: name, version: '0.1.0', modules: const {}),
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
}) => SignInSucceeded(
  tokens: TokenSet(
    accessToken: accessToken,
    refreshToken: refresh,
    expiresAt: DateTime.now().add(const Duration(hours: 1)),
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

  AccountSessions sessions({Duration lock = const Duration(seconds: 5)}) =>
      AccountSessions(
        base: accounts,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
        httpClient: MockClient((_) async => http.Response('{}', 404)),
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

  /// Files under the app folder with their contents, to see what an app start wrote.
  Map<String, String> files() => {
    if (root.existsSync())
      for (final e in root.listSync(recursive: true))
        if (e is File) e.path.substring(root.path.length): e.readAsStringSync(),
  };

  Future<void> dispose() => support.delete(recursive: true);

  Future<AppStorage> open() =>
      AppStorage.open(supportDirectory: () async => support);
}

/// A server that answers nothing: the app start must not need the network.
http.Client silentNetwork() => MockClient((_) async => http.Response('', 404));
