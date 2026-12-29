import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';

import 'stube_language.dart';

/// Decides the language of an app's translated screens: the phone's, and while somebody is
/// signed in the one they chose for their account (interface-language design D5).
///
/// An app puts it above its navigator and tells it through [StubeLanguageHostState.follow] who
/// is signed in.
class StubeLanguageHost extends StatefulWidget {
  /// Creates the host for [child].
  const StubeLanguageHost({required this.child, super.key});

  /// The app.
  final Widget child;

  /// The host around [context], or null where a test shows a screen on its own.
  static StubeLanguageHostState? maybeOf(BuildContext context) =>
      context.findAncestorStateOfType<StubeLanguageHostState>();

  @override
  State<StubeLanguageHost> createState() => StubeLanguageHostState();
}

/// Holds the language of a [StubeLanguageHost].
class StubeLanguageHostState extends State<StubeLanguageHost>
    with WidgetsBindingObserver {
  StubeLanguage _device = _deviceLanguage();
  StubeLanguage? _chosen;
  AccountLanguage? _account;
  bool _answered = false;
  int _choices = 0;

  static StubeLanguage _deviceLanguage() => StubeLanguage.ofDevice(
    WidgetsBinding.instance.platformDispatcher.locales,
  );

  /// Uses the choice of [account] from now on, or the phone's language when it is null. The last
  /// known choice applies at once; the server is asked once for a newer one.
  ///
  /// With [renew] false the question never renews the sign-in: an app that paces that itself
  /// calls [askAgain] when it has done so.
  void follow(AccountLanguage? account, {bool renew = true}) {
    if (identical(account?.session, _account?.session)) return;
    _account = account;
    _answered = false;
    setState(() => _chosen = StubeLanguage.ofTag(account?.saved()));
    if (account != null) unawaited(_refresh(account, renew: renew));
  }

  /// Asks the server of [session] unless it has answered already.
  void askAgain(AccountSession session) {
    final account = _account;
    if (account == null || _answered || !identical(account.session, session)) {
      return;
    }
    unawaited(_refresh(account, renew: false));
  }

  /// Saves [language] for the account that is signed in and uses it at once; null is the language
  /// of each device. It throws and changes nothing when the server did not take it.
  Future<void> choose(StubeLanguage? language) async {
    final account = _account;
    if (account == null) throw StateError('nobody is signed in');
    bool isCurrent() => mounted && identical(_account, account);
    await account.choose(language?.tag, isCurrent: isCurrent);
    if (!isCurrent()) return;
    // An answer to an earlier question would bring the old choice back.
    _choices++;
    _answered = true;
    setState(() => _chosen = language);
  }

  Future<void> _refresh(AccountLanguage account, {required bool renew}) async {
    final choices = _choices;
    bool isCurrent() =>
        mounted && identical(_account, account) && choices == _choices;
    try {
      final chosen = await account.refresh(isCurrent: isCurrent, renew: renew);
      if (!isCurrent()) return;
      _answered = true;
      setState(() => _chosen = StubeLanguage.ofTag(chosen));
    } on Object {
      // Offline, or a server that does not say: the last known choice stays.
    }
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeLocales(List<Locale>? locales) =>
      setState(() => _device = _deviceLanguage());

  @override
  Widget build(BuildContext context) => StubeLanguageScope(
    language: _chosen ?? _device,
    device: _device,
    chosen: _chosen,
    child: widget.child,
  );
}
