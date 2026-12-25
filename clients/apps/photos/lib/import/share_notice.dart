import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';

import 'foreground_import.dart';

/// Shows and takes back the phone's "A share needs you" notification.
abstract interface class ShareNoticePoster {
  /// Shows it for [share]; false when the phone does not let the app show one.
  Future<bool> post(String account, String share);

  /// Takes it back for [share].
  Future<void> cancel(String account, String share);

  /// Takes back every one of [account].
  Future<void> forget(String account);

  /// Takes back those of every account that is not in [accounts].
  Future<void> retain(Set<String> accounts);
}

/// The Android side. Nothing here fails: a phone without it shows nothing.
final class MethodChannelShareNotices implements ShareNoticePoster {
  /// The channel of this engine.
  const MethodChannelShareNotices();

  static const _channel = MethodChannel('dev.stube.photos/share_notice');

  Future<Object?> _call(String method, Map<String, Object?> arguments) async {
    try {
      return await _channel.invokeMethod<Object?>(method, arguments);
    } on MissingPluginException {
      return null;
    } on PlatformException {
      return null;
    }
  }

  @override
  Future<bool> post(String account, String share) async =>
      await _call('post', {'account': account, 'share': share}) == true;

  @override
  Future<void> cancel(String account, String share) =>
      _call('cancel', {'account': account, 'share': share});

  @override
  Future<void> forget(String account) => _call('forget', {'account': account});

  @override
  Future<void> retain(Set<String> accounts) =>
      _call('retain', {'accounts': accounts.toList()});
}

/// Keeps one notification per share that has a file held after a week (photos-share-import 7.5):
/// told once, and gone when the person has decided. What was told is kept in [record], so a
/// restart or a swiped away notification does not tell it again.
final class ShareNotices {
  /// The notices of [account], remembered in [record].
  ShareNotices({
    required this.record,
    required this.account,
    required this.poster,
  });

  /// Where what was told and what is shown is kept.
  final File record;

  /// The account the shares belong to.
  final String account;

  /// The phone.
  final ShareNoticePoster poster;

  Future<void> _last = Future.value();

  /// [held] are the shares that now have a file held after its week.
  Future<void> sync(Set<String> held) =>
      _last = _last.then((_) => _sync(held)).catchError((Object _) {});

  Future<void> _sync(Set<String> held) async {
    var told = <String>{};
    var shown = <String>{};
    try {
      final json = jsonDecode(await record.readAsString()) as Map;
      told = {...(json['told'] as List).cast<String>()};
      shown = {...(json['shown'] as List).cast<String>()};
    } on Object {
      // None yet, or unreadable: at worst a share is told once more.
    }
    var changed = false;
    for (final share in held.difference(told)) {
      if (!await poster.post(account, share)) continue;
      told.add(share);
      shown.add(share);
      changed = true;
    }
    for (final share in shown.difference(held)) {
      await poster.cancel(account, share);
      shown.remove(share);
      changed = true;
    }
    if (!changed) return;
    final next = File('${record.path}.next');
    await next.writeAsString(
      jsonEncode({'told': told.toList(), 'shown': shown.toList()}),
      flush: true,
    );
    await next.rename(record.path);
  }
}

/// The record of [ShareNotices] beside the account's import queue under [durable].
File shareNoticesFileFor(Directory durable) =>
    File('${durable.path}/import/notices.json');

/// Syncs [notices] with [engine] now and after each change of a share, until the returned
/// function is called.
void Function() followShareNotices(
  ForegroundImport engine,
  ShareNotices notices, {
  DateTime Function() now = DateTime.now,
}) {
  var reading = false;
  var again = false;
  var over = false;
  Future<void> look() async {
    if (reading) {
      again = true;
      return;
    }
    reading = true;
    try {
      do {
        again = false;
        final held = await engine.queue.heldForTheWeek(now());
        if (over) return;
        await notices.sync(held);
      } while (again && !over);
    } on Object {
      // The queue is closing: the next change or start looks again.
    } finally {
      reading = false;
    }
  }

  final sub = engine.progress.listen((_) => unawaited(look()));
  unawaited(look());
  return () {
    over = true;
    unawaited(sub.cancel());
  };
}
