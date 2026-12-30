import 'dart:async';
import 'dart:math' show max;

import 'package:flutter/foundation.dart' show defaultTargetPlatform;

import '../photos_backup_status.dart' show PhotosBackupHold;
import '../texts/backup_words.dart';
import 'run_keeper.dart';
import 'run_progress.dart';

/// Says on the phone's own card of a held run (the iPhone's progress card, Android's
/// notification) how the run stands: how many items are left, or what it waits for (mobile-apps
/// 16.2d). The words are made here, so both phones say the same as the Backup screen.
///
/// The phones drop updates that come too fast, so at most one goes out [every] so often and the
/// newest one always does.
final class RunCard {
  /// The card of the runs [_keeper] holds.
  RunCard(
    this._keeper, {
    this.every = const Duration(seconds: 1),
    this.words = _english,
  });

  static BackupWords _english() => const EnglishBackupWords();

  /// The words of the language now.
  final BackupWords Function() words;

  final RunKeeper _keeper;

  /// The shortest time between two updates.
  final Duration every;

  Timer? _pause;
  RunCardText? _next;
  RunCardText? _shown;
  int? _runId;
  int? _bar;

  /// How [progress] stands.
  void show(RunProgress progress) {
    if (progress.isFinal) return;
    if (progress.runId != _runId) {
      _runId = progress.runId;
      _bar = null;
    }
    // An item that is sent again, or one more that turns up, does not take the bar back.
    if (progress.fraction case final fraction?) {
      _bar = max(_bar ?? 0, (fraction * barSteps).floor());
    }
    final over = progress.itemsOver;
    final left = progress.itemsLeft;
    _put((
      words: runCardWords(progress, words()),
      done: over,
      total: left == null || left + over == 0 ? null : left + over,
      bar: _bar,
    ));
  }

  /// What a press waits for before its run can start.
  void waitFor(PhotosBackupHold hold) => _put((
    words: hold.itemLabelOn(defaultTargetPlatform, words: words()),
    done: 0,
    total: null,
    bar: _bar,
  ));

  /// The hold is over or a new one begins: nothing of it is said any more.
  void clear() {
    _pause?.cancel();
    _pause = null;
    _next = _shown = null;
    _runId = _bar = null;
  }

  void _put(RunCardText text) {
    _next = text;
    if (_pause == null) _send();
  }

  void _send() {
    _pause = null;
    final text = _next;
    _next = null;
    if (text == null || text == _shown) return;
    _shown = text;
    _pause = Timer(every, _send);
    unawaited(
      _keeper.show(
        done: text.done,
        total: text.total,
        words: text.words,
        bar: text.bar,
      ),
    );
  }

  /// What a full bar counts: fine enough that one item of a large library moves it.
  static const barSteps = 1000000;
}

/// One update of the card: its [words], the items whose turn is over of all, and how far the bar
/// is of [RunCard.barSteps] (null while that is not known).
typedef RunCardText = ({String words, int done, int? total, int? bar});

/// What the card says of [progress]: the wait while there is one, because a number would stand
/// still, else how many items are left.
String runCardWords(
  RunProgress progress, [
  BackupWords words = const EnglishBackupWords(),
]) {
  if (progress.waitsFor case final code?) {
    return (PhotosBackupHold.fromCode(code) ?? PhotosBackupHold.offline)
        .itemLabelOn(defaultTargetPlatform, words: words);
  }
  final left = progress.itemsLeft;
  if (left == null || left + progress.itemsOver == 0) {
    return words.cardLooking;
  }
  return left == 0 ? words.cardFinishing : words.cardLeft(left);
}
