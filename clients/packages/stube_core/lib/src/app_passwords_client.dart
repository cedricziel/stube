import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'household_request.dart';
import 'server_info.dart';
import 'step_up.dart';

/// Connects phones to one app of one household with app passwords.
final class AppPasswordsClient {
  /// Creates a client for the module [app] in [household].
  const AppPasswordsClient({
    required this.session,
    required this.household,
    required this.app,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  }) : _freshToken = null;

  AppPasswordsClient._fresh(AppPasswordsClient from, String this._freshToken)
    : session = from.session,
      household = from.household,
      app = from.app,
      httpClient = from.httpClient,
      isCurrent = from.isCurrent,
      onAuthenticationFailure = from.onAuthenticationFailure;

  /// The access token of a [StepUp], used instead of the session's.
  final String? _freshToken;

  /// The account that connects a phone.
  final AccountSession session;

  /// The household whose data the phone will see.
  final String household;

  /// The module's id, such as `calendar`.
  final String app;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The same requests with the [accessToken] of a fresh sign-in. A refusal of that token never
  /// refreshes or ends [session].
  AppPasswordsClient steppedUp(String accessToken) =>
      AppPasswordsClient._fresh(this, accessToken);

  /// What a phone's account form asks for, and the phones connected so far.
  ///
  /// A [FormatException] when the server offers no CalDAV or CardDAV for [app].
  Future<PhoneSetup> read() async {
    final info = ServerInfo.fromDiscovery(await CoreApi(_api).getDiscovery());
    final protocols = info.modules[app]?.protocols ?? const <String>[];
    final account = protocols.contains('caldav')
        ? 'CalDAV'
        : protocols.contains('carddav')
        ? 'CardDAV'
        : throw const FormatException('No phone account for this app');
    final me = await _api.get<Object?>('/api/v1/me');
    if (me case {'username': final String username}) {
      final base = '${info.publicUrl ?? session.server.origin}'.replaceFirst(
        RegExp(r'/+$'),
        '',
      );
      return PhoneSetup(
        account: account,
        // The CalDAV and CardDAV routes end in a slash.
        address: '$base/dav/${Uri.encodeComponent(app)}/',
        username: username,
        phones: await list(),
      );
    }
    throw const FormatException('Unexpected profile');
  }

  /// The account's app passwords of [household] that can read [app].
  Future<List<ConnectedPhone>> list() async {
    final rows = await _api
        .pages('/api/v1/me/app-passwords', item: ConnectedPhone._parse)
        .toList();
    return [
      for (final (phone, home, scopes) in rows)
        if (home == household && scopes.contains('$app:read'))
          ConnectedPhone._(phone.id, phone.name, phone.lastUsedAt, [
            for (final other in {
              for (final scope in scopes) '$scope'.split(':').first,
            })
              if (other != app) other,
          ]),
    ];
  }

  /// What this household's devices can sync, and which already do.
  Future<DeviceSetup> readDeviceSetup() async {
    final modules = _api.pages(
      '/api/v1/household/modules',
      item: (row) => switch (row) {
        {
          'id': final String id,
          'enabled': true,
          'protocols': final List<Object?> protocols,
        }
            when protocols.contains('caldav') ||
                protocols.contains('carddav') =>
          id,
        _ => null,
      },
    );
    final rows = _api.pages(
      '/api/v1/me/app-passwords',
      item: ConnectedPhone._parse,
    );
    return DeviceSetup(
      [await for (final id in modules) ?id],
      [
        await for (final (phone, home, scopes) in rows)
          if (home == household)
            DeviceConnection(phone.id, phone.name, {
              for (final scope in scopes) '$scope'.split(':').first,
            }),
      ],
    );
  }

  /// Makes the link that sets up the device called [name] for [apps] and ends the app passwords
  /// [replaces] once the device uses the new one. The link works once; never keep or log it.
  ///
  /// It ends with the sign-in of [session], because a [StepUp] ends its own at once. The server
  /// asks for a recent sign-in as for [create].
  Future<Uri> setUpDevice(
    String name, {
    required List<String> apps,
    List<String> replaces = const [],
  }) async {
    final made = await CoreApi(_api).createDeviceSetup(
      body: DeviceSetupRequest(
        name: name,
        apps: apps,
        replaces: replaces,
        session: session.record.sessionId,
      ),
    );
    return Uri.parse(made.url);
  }

  /// Creates a password for the phone called [name], with access to [app] only, and returns its
  /// value. Never log it.
  ///
  /// Keep [key] while no answer came, so a retry returns the same password. The server asks for a
  /// recent sign-in with a [StubeProblem] of type [stepUpRequired].
  Future<String> create(String name, {required String key}) async {
    final created = await _api.post<Object?>(
      '/api/v1/me/app-passwords',
      body: {
        'name': name,
        'scopes': ['$app:read', '$app:write'],
      },
      idempotencyKey: key,
    );
    if (created case {'password': final String password}) return password;
    throw const FormatException('Unexpected app password');
  }

  /// Ends the access of [phone]. One that is already gone counts as ended.
  Future<void> revoke(ConnectedPhone phone) async {
    try {
      await CoreApi(_api).revokeAppPassword(id: Uri.encodeComponent(phone.id));
    } on StubeProblem catch (problem) {
      if (problem.status != 404) rethrow;
    }
  }

  StubeClient get _api => StubeClient(
    baseUrl: session.server.origin,
    httpClient: GuardedTransport(httpClient, () {
      if (!isCurrent() || session.tokens.household != household) {
        throw StateError('Household changed');
      }
    }),
    auth: switch (_freshToken) {
      final token? => FreshSignIn(token),
      null => AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    },
  );
}

/// The apps that a device can sync by itself, and the household's connected devices.
final class DeviceSetup {
  /// Creates the setup.
  const DeviceSetup(this.apps, this.connections);

  /// The ids of the household's apps with CalDAV or CardDAV.
  final List<String> apps;

  /// The account's app passwords of this household.
  final List<DeviceConnection> connections;

  /// The connections of the device called [name] that a setup of [chosen] ends, and whether one
  /// stays because it opens an app that is not chosen.
  ({List<DeviceConnection> ends, bool stays}) connected(
    String name,
    Set<String> chosen,
  ) {
    final key = name.trim().toLowerCase();
    final own = connections.where(
      (one) => one.name.toLowerCase() == key && one.apps.any(apps.contains),
    );
    final ends = [
      for (final one in own)
        if (chosen.containsAll(one.apps)) one,
    ];
    return (ends: ends, stays: ends.length < own.length);
  }
}

/// An app password as a device's connection.
final class DeviceConnection {
  /// Creates the connection.
  const DeviceConnection(this.id, this.name, this.apps);

  /// The app password's id.
  final String id;

  /// What its owner called the device.
  final String name;

  /// The ids of the modules it opens.
  final Set<String> apps;
}

/// What a phone needs to sync one app.
final class PhoneSetup {
  /// Creates the setup.
  const PhoneSetup({
    required this.account,
    required this.address,
    required this.username,
    required this.phones,
  });

  /// What phones call the account: `CalDAV` or `CardDAV`.
  final String account;

  /// The server address, ending in a slash.
  final String address;

  /// The username to sign in with.
  final String username;

  /// The phones connected so far.
  final List<ConnectedPhone> phones;

  /// Whether [address] only works on the server itself.
  bool get isLoopback {
    final host = Uri.parse(address).host;
    return host == 'localhost' ||
        host.endsWith('.localhost') ||
        host.startsWith('127.') ||
        host == '::1' ||
        host == '0.0.0.0';
  }

  /// Whether [address] starts with https.
  bool get isSecure => Uri.parse(address).isScheme('https');
}

/// An app password without its value.
final class ConnectedPhone {
  const ConnectedPhone._(
    this.id,
    this.name,
    this.lastUsedAt, [
    this.otherApps = const [],
  ]);

  static (ConnectedPhone, String, List<Object?>) _parse(Object? row) {
    if (row case {
      'id': final String id,
      'name': final String name,
      'household_id': final String household,
      'scopes': final List<Object?> scopes,
      'last_used_at': final String? used,
    }) {
      return (
        ConnectedPhone._(id, name, used == null ? null : DateTime.parse(used)),
        household,
        scopes,
      );
    }
    throw const FormatException('Unexpected app password');
  }

  /// The app password's id.
  final String id;

  /// What its owner called the phone.
  final String name;

  /// When it last signed in, or null for never.
  final DateTime? lastUsedAt;

  /// The ids of the other modules its password opens, which revoking it cuts off too.
  final List<String> otherApps;
}
