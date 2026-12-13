import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'app_storage.dart';
import 'server_connect_screen.dart';
import 'sign_in_step.dart';
import 'signed_in_screen.dart';
import 'touch_target.dart';

/// What the app has once account storage is granted.
class _Services {
  _Services(this.registry, this.sessions);

  final ServerRegistry registry;
  final AccountSessions sessions;
}

sealed class _Page {
  const _Page();
}

class _Opening extends _Page {
  const _Opening();
}

/// The folder could not be kept out of backups, so no account is touched.
class _NotPrivate extends _Page {
  const _NotPrivate();
}

class _TryAgain extends _Page {
  const _TryAgain(this.message);

  final String message;
}

class _Connect extends _Page {
  const _Connect([this.notice]);

  final String? notice;
}

class _SignIn extends _Page {
  const _SignIn(this.server, this.notice);

  final Server server;
  final String notice;
}

class _SignedIn extends _Page {
  const _SignedIn(this.session);

  final AccountSession session;
}

/// The app's start: open the private folder, read the saved servers, restore the saved accounts
/// and show the screen that fits (mobile-apps group 17).
///
/// The folder is created and kept out of backups before anything is built on it, so no account or
/// server file is written earlier. Accounts are touched only when [AppStorage.accounts] is
/// granted: on a refusal, even over records an earlier run left, nothing account-related is built,
/// read or written, and the person can try again. Restoring only reads; whatever it cannot use is
/// explained in plain words and nothing is deleted.
class AppRoot extends StatefulWidget {
  /// Creates the root.
  const AppRoot({
    required this.httpClient,
    required this.openStorage,
    required this.secrets,
    this.lockTimeout,
    this.createSessions,
    super.key,
  });

  /// The client every server request goes through.
  final http.Client httpClient;

  /// Opens the private folder; a test passes one over a temp directory.
  final Future<AppStorage> Function() openStorage;

  /// Where refresh tokens are kept.
  final SecretStore secrets;

  /// How long a start waits for another task's lock; the account defaults when null.
  final Duration? lockTimeout;

  /// Builds the account sessions over a granted folder; a test passes one that records calls.
  final AccountSessions Function(Directory base)? createSessions;

  @override
  State<AppRoot> createState() => _AppRootState();
}

class _AppRootState extends State<AppRoot> {
  AppStorage? _storage;
  _Services? _services;
  _Page _page = const _Opening();

  @override
  void initState() {
    super.initState();
    unawaited(_start());
  }

  AccountSessions _newSessions(Directory base) {
    final factory = widget.createSessions;
    if (factory != null) {
      return factory(base);
    }
    final timeout = widget.lockTimeout;
    return timeout == null
        ? AccountSessions(
            base: base,
            secrets: widget.secrets,
            hooks: const AccountSignOutHooks.none(),
            httpClient: widget.httpClient,
          )
        : AccountSessions(
            base: base,
            secrets: widget.secrets,
            hooks: const AccountSignOutHooks.none(),
            httpClient: widget.httpClient,
            adoptLockTimeout: timeout,
            restoreLockTimeout: timeout,
            storageLockTimeout: timeout,
          );
  }

  /// The servers and sessions over a granted folder.
  Future<_Services> _build(AppStorage storage, Directory base) async {
    final registry = kDebugMode
        ? ServerRegistry.debug(
            httpClient: widget.httpClient,
            storage: FileServerStorage(storage.serversFile),
          )
        : ServerRegistry.release(
            httpClient: widget.httpClient,
            storage: FileServerStorage(storage.serversFile),
          );
    await registry.load();
    return _Services(registry, _newSessions(base));
  }

  /// Opens the folder when it is not open, applies the exclusion again when it was refused, then
  /// restores and routes. Safe to call again.
  Future<void> _start() async {
    setState(() => _page = const _Opening());
    final _Services services;
    try {
      var storage = _storage ??= await widget.openStorage();
      if (storage.accounts is AccountFolderRefused) {
        storage = _storage = await storage.retry();
      }
      final folder = storage.accounts;
      if (folder is! AccountFolderGranted) {
        if (mounted) {
          setState(() => _page = const _NotPrivate());
        }
        return;
      }
      services = _services ??= await _build(storage, folder.base);
    } on Object {
      if (mounted) {
        setState(
          () => _page = const _TryAgain(
            "Photos can't use this phone's storage. Try again.",
          ),
        );
      }
      return;
    }
    final RestoreResult result;
    try {
      result = await services.sessions.restore(services.registry.servers);
    } on Object {
      if (mounted) {
        setState(
          () => _page = const _TryAgain(
            "Couldn't read your saved sign-in from this phone. Try again.",
          ),
        );
      }
      return;
    }
    if (mounted) {
      setState(() => _page = _route(result, services.registry));
    }
  }

  /// A signed-in account wins; then one that has to sign in again; then the first one that could
  /// not be used and why.
  _Page _route(RestoreResult result, ServerRegistry registry) {
    if (result.sessions.isNotEmpty) {
      return _SignedIn(result.sessions.first);
    }
    switch (result.storage) {
      case RestoreStorage.busy:
        return const _TryAgain(
          'Another task is using your saved accounts. Try again in a moment.',
        );
      case RestoreStorage.unreadable:
        return const _TryAgain(
          "Couldn't read your saved accounts from this phone. Try again.",
        );
      case RestoreStorage.ok:
        break;
    }
    for (final entry in result.unavailable) {
      final page = _unavailable(entry, registry);
      if (page != null) {
        return page;
      }
    }
    if (result.signedOut.isNotEmpty) {
      final server = _serverOf(result.signedOut.first, registry);
      if (server != null) {
        return _SignIn(server, 'You were signed out. Sign in again.');
      }
    }
    return const _Connect();
  }

  _Page? _unavailable(UnavailableAccount entry, ServerRegistry registry) {
    switch (entry.reason) {
      case UnavailableReason.serverNotConfigured:
        return const _Connect(
          "This account's server isn't saved on this phone. "
          'Enter its address to sign in again.',
        );
      case UnavailableReason.recordInvalid:
        return const _Connect(
          "A saved account on this phone can't be used. "
          'Enter your server address to sign in again.',
        );
      case UnavailableReason.issuerMismatch:
      case UnavailableReason.endpointMismatch:
        return const _Connect(
          "This server's sign-in setup is not the one you signed in to, so "
          "the app won't use it. Check the address.",
        );
      case UnavailableReason.pendingAdopt:
        final server = _serverOf(entry.record, registry);
        return server == null
            ? const _Connect()
            : _SignIn(
                server,
                "Your last sign-in didn't finish. Sign in again.",
              );
      case UnavailableReason.accountLocked:
        return const _TryAgain(
          'Another task is using your account. Try again in a moment.',
        );
      case UnavailableReason.lockUnavailable:
      case UnavailableReason.keystoreUnavailable:
        return const _TryAgain(
          "Couldn't read your saved sign-in from this phone. Try again.",
        );
      case UnavailableReason.storageUnavailable:
        return const _TryAgain(
          "Couldn't read your saved accounts from this phone. Try again.",
        );
    }
  }

  static Server? _serverOf(AccountRecord record, ServerRegistry registry) {
    final origin = canonicalOrigin(record.server);
    for (final server in registry.servers) {
      if (canonicalOrigin(server.origin) == origin) {
        return server;
      }
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final services = _services;
    return switch (_page) {
      _Opening() => const Scaffold(body: StubeLoading(label: 'Opening Photos')),
      _NotPrivate() => _Message(
        message: "Can't keep your account private on this device right now. Try again.",
        onRetry: _start,
      ),
      _TryAgain(:final message) => _Message(message: message, onRetry: _start),
      _Connect(:final notice) => ServerConnectScreen(
        registry: services!.registry,
        notice: notice,
      ),
      _SignIn(:final server, :final notice) => _Centered(
        child: SignInStep(
          server: server,
          title: 'Sign in to ${canonicalOrigin(server.origin)}',
          notice: notice,
          signInHint: 'Sign-in comes in the next update.',
          onUseAnotherAddress: () => setState(() => _page = const _Connect()),
        ),
      ),
      _SignedIn(:final session) => SignedInScreen(session: session),
    };
  }
}

/// A screen with one scrolling column, as wide as a phone at most.
class _Centered extends StatelessWidget {
  const _Centered({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: child,
            ),
          ),
        ),
      ),
    );
  }
}

/// Something the app could not do right now, and the button that does it again.
class _Message extends StatelessWidget {
  const _Message({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return _Centered(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Focus(
            autofocus: true,
            child: Semantics(
              header: true,
              liveRegion: true,
              child: Text(
                message,
                style: Theme.of(context).textTheme.titleLarge,
              ),
            ),
          ),
          SizedBox(height: tokens.space6),
          FilledButton(
            onPressed: onRetry,
            style: touchTarget(),
            child: const Text('Try again'),
          ),
        ],
      ),
    );
  }
}
