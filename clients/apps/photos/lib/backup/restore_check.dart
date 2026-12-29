/// What a restored server lost of this phone's backup (mobile-apps A38).
library;

import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'backup_ledger.dart';
import 'library_source.dart' show namesSharedAlbum;

/// How far before the backup a file is still checked: the backup takes time, and it costs
/// only a few more questions.
const restoreMargin = Duration(hours: 24);

// The most files one question names.
const _batch = 100;

/// Whether the server made [id] after [time], in milliseconds since the epoch. A UUIDv7 says
/// so in its first 48 bits; one that is not is checked rather than trusted.
bool madeAfter(String id, int time) {
  final uuid = id.substring(id.lastIndexOf(':') + 1);
  if (uuid.length != 36 || uuid[14] != '7') return true;
  final made = int.tryParse(
    uuid.substring(0, 8) + uuid.substring(9, 13),
    radix: 16,
  );
  return made == null || made > time;
}

/// A restore of the server, as `GET /api/v1/me/households` lists it.
final class RestoreMarker {
  /// The restore [id] of a backup taken at [backupTakenAt].
  const RestoreMarker({required this.id, required this.backupTakenAt});

  /// Its id.
  final String id;

  /// When the backup that was restored was taken, on the server's clock.
  final DateTime backupTakenAt;
}

/// Where the check of the account whose private folder is [durable] is kept.
File restoreCheckFile(Directory durable) =>
    File('${durable.path}/restore-check.json');

/// What the server says of one file id.
enum ServerFile {
  /// It is there, also when it is in the trash.
  exists,

  /// It is not there.
  gone,

  /// The server does not say. Never taken for [gone].
  unknown,
}

/// The server's answer to which files it has.
abstract interface class RestoredFiles {
  /// The state of each of [fileIds], at most 100. An id without an answer is
  /// [ServerFile.unknown]. A question that fails throws.
  Future<Map<String, ServerFile>> states(List<String> fileIds);
}

/// The record of the albums made from the phone's, for what a restore lost of it.
abstract interface class RestoredAlbums {
  /// The server lost files of [localIds]. Whenever one of them is sent again, now or once it is
  /// covered again, it belongs into its albums again.
  Future<void> unsent(Set<String> localIds);

  /// Forgets the albums made after [backupTaken] that the server does not have. A question
  /// that fails throws.
  Future<void> forgetLost(DateTime backupTaken);
}

/// What the phone holds now, by the phone's ids.
final class PhoneContents {
  /// Items [present] on the phone, of which [covered] are what is backed up now.
  const PhoneContents({
    required this.present,
    required this.covered,
    required this.includeVideos,
    this.tickedShared,
    this.unreadShared = const {},
  });

  /// The ticked shared albums that could not be read: what may be in one of them is not
  /// decided.
  final Set<String> unreadShared;

  /// The ticked shared albums. What came only from others is not looked for on the phone.
  final Set<String>? tickedShared;

  /// Every item of the library and the ticked shared albums.
  final Set<String> present;

  /// Those the current choice covers.
  final Set<String> covered;

  /// Whether videos, paired ones too, are backed up.
  final bool includeVideos;
}

/// Where the check stands.
final class RestoreStatus {
  /// A status.
  const RestoreStatus({
    required this.pending,
    required this.restored,
    required this.resent,
    required this.notOnPhone,
    required this.notCovered,
    this.report = false,
    this.unanswered = false,
    this.heldUpBy = const {},
  });

  /// A restore is known and not yet checked: nothing may be called backed up.
  final bool pending;

  /// The server has been restored, checked or not.
  final bool restored;

  /// Items the last restore lost that are sent again.
  final int resent;

  /// Items lost on the server that are not on the phone.
  final int notOnPhone;

  /// Items lost on the server that are not part of what is backed up now.
  final int notCovered;

  /// A check has finished and what it found has not been put away.
  final bool report;

  /// The server did not answer for some files the last time it was asked.
  final bool unanswered;

  /// The ticked shared albums that could not be read and keep the check open.
  final Set<String> heldUpBy;
}

/// The check of one device's ledger after a restore of the server. What it knows is kept in the
/// account's private folder, so a restore it has seen stays pending without the server.
final class RestoreCheck {
  /// The check of [deviceId], kept in [file].
  RestoreCheck({
    required this.file,
    required this.ledger,
    required this.deviceId,
  });

  /// The check of the account whose private folder is [durable].
  RestoreCheck.of(
    Directory durable, {
    required BackupLedger ledger,
    required String deviceId,
  }) : this(
         file: restoreCheckFile(durable),
         ledger: ledger,
         deviceId: deviceId,
       );

  /// Where the state is kept.
  final File file;

  /// The device's ledger.
  final BackupLedger ledger;

  /// The device.
  final String deviceId;

  /// Where the check stands, from what is kept.
  Future<RestoreStatus> status() async => _read().status;

  /// Takes in the restores the server lists; `null` is a server that does not list any.
  Future<RestoreStatus> note(List<RestoreMarker>? restores) async =>
      _change((state) {
        final unseen = [
          for (final marker in restores ?? const <RestoreMarker>[])
            if (!state.seen.contains(marker.id) &&
                !state.pending.contains(marker.id))
              marker,
        ];
        if (unseen.isEmpty) return;
        // What was answered before this restore says nothing about it.
        state.askedUpTo = null;
        state.waiting.clear();
        state.heldUpBy.clear();
        state.report = false;
        state.unanswered = false;
        // Counts of what is sent again belong to one check.
        if (state.pending.isEmpty) state.resent.clear();
        for (final marker in unseen) {
          final cutoff = marker.backupTakenAt
              .subtract(restoreMargin)
              .millisecondsSinceEpoch;
          state.cutoff = min(state.cutoff ?? cutoff, cutoff);
          state.pending.add(marker.id);
        }
      });

  /// Asks [files] about every file made since the backup and drops the links to the lost ones;
  /// [phone] is asked only when something is lost. Each answered batch is kept, so a run that
  /// ends early goes on from there. A question that fails throws. The check is done once every
  /// file was answered for and what it lost could be told.
  Future<RestoreStatus> run(
    RestoredFiles files,
    Future<PhoneContents> Function() phone, {
    RestoredAlbums? albums,
  }) async {
    final before = _read();
    final cutoff = before.cutoff;
    if (before.pending.isEmpty || cutoff == null) return before.status;
    // The folder is made again only if it was made after the backup itself.
    await _forgetLostFolder(files, cutoff + restoreMargin.inMilliseconds);
    final rows = <String, List<AssetRow>>{};
    for (final row in await ledger.linkedRows(deviceId)) {
      if (madeAfter(row.fileId!, cutoff)) (rows[row.fileId!] ??= []).add(row);
    }
    // Ids are in the order they were made, so the last one asked stands for all before it.
    final ids = [
      for (final id in rows.keys.toList()..sort())
        if (before.waiting.contains(id) ||
            id.compareTo(before.askedUpTo ?? '') > 0)
          id,
    ];
    final waiting = {
      for (final id in before.waiting)
        if (rows.containsKey(id)) id,
    };
    PhoneContents? contents;
    final heldUpBy = <String>{};
    var unanswered = false;
    for (var at = 0; at < ids.length; at += _batch) {
      final asked = ids.sublist(at, min(at + _batch, ids.length));
      final Map<String, ServerFile> told;
      try {
        told = await files.states(asked);
      } on Object {
        _change((state) => state.unanswered = true);
        rethrow;
      }
      final gone = <AssetRow>[];
      for (final id in asked) {
        waiting.remove(id);
        switch (told[id] ?? ServerFile.unknown) {
          case ServerFile.unknown:
            waiting.add(id);
            unanswered = true;
          case ServerFile.gone:
            gone.addAll(rows[id]!);
          case ServerFile.exists:
        }
      }
      if (gone.isNotEmpty) {
        contents ??= await phone();
        waiting.addAll(await _lose(gone, contents, heldUpBy, albums));
      }
      final upTo = asked.last;
      _change((state) {
        // A restore noted since starts the questions over.
        if (!_same(state.pending, before.pending)) return;
        if (upTo.compareTo(state.askedUpTo ?? '') > 0) state.askedUpTo = upTo;
        state.waiting
          ..clear()
          ..addAll(waiting);
        state.heldUpBy.addAll(heldUpBy);
      });
    }
    if (waiting.isEmpty && albums != null) {
      try {
        await albums.forgetLost(
          DateTime.fromMillisecondsSinceEpoch(
            cutoff + restoreMargin.inMilliseconds,
            isUtc: true,
          ),
        );
      } on Object {
        _change((state) => state.unanswered = true);
        rethrow;
      }
    }
    // Only what was known when the files were asked about: a restore noted since stays
    // pending, and keeps how far back to look.
    return _change((state) {
      if (_same(state.pending, before.pending)) {
        state.unanswered = unanswered;
        state.heldUpBy
          ..clear()
          ..addAll(heldUpBy);
      }
      if (waiting.isNotEmpty) return;
      state.report = true;
      state.seen.addAll(before.pending);
      state.pending.removeAll(before.pending);
      if (state.pending.isEmpty) {
        state.cutoff = null;
        state.askedUpTo = null;
        state.waiting.clear();
      }
    });
  }

  // Counts and unlinks the rows of lost files; returns the files of those that cannot be
  // decided because a shared album they are in could not be read.
  Future<Set<String>> _lose(
    List<AssetRow> gone,
    PhoneContents contents,
    Set<String> heldUpBy,
    RestoredAlbums? albums,
  ) async {
    final undecided = <String>{};
    final lost = <LostLink>[];
    final resent = <String>{};
    final notOnPhone = <String>{};
    final notCovered = <String>{};
    for (final row in gone) {
      final unticked = fromUntickedAlbum(row, contents.tickedShared);
      final covered = contents.covered.contains(row.localId);
      if (!unticked &&
          !covered &&
          !fromUntickedAlbum(row, contents.unreadShared) &&
          row.sharedAlbumIds != null &&
          contents.unreadShared.isNotEmpty) {
        undecided.add(row.fileId!);
        heldUpBy.addAll(
          (jsonDecode(row.sharedAlbumIds!) as List<Object?>)
              .whereType<String>()
              .where((id) => namesSharedAlbum(contents.unreadShared, id)),
        );
        continue;
      }
      final onPhone = unticked || contents.present.contains(row.localId);
      final video = row.resource == 'video' || row.resource == 'paired_video';
      final sendable =
          onPhone && !unticked && covered && (contents.includeVideos || !video);
      (sendable
              ? resent
              : onPhone
              ? notCovered
              : notOnPhone)
          .add(row.localId);
      lost.add((
        key: AssetKey(
          deviceId: deviceId,
          localId: row.localId,
          resource: row.resource,
        ),
        fileId: row.fileId!,
        sendable: sendable,
      ));
    }
    // Counted before the links go: a run that ends in between counts the same items again.
    _change((state) {
      state.resent.addAll(resent);
      state.notOnPhone.addAll(notOnPhone);
      state.notCovered.addAll(notCovered);
    });
    // Before the links go, so that a run that ends in between tells the albums again.
    if (lost.isNotEmpty) {
      await albums?.unsent({for (final link in lost) link.key.localId});
    }
    await ledger.dropLostLinks(lost);
    return undecided;
  }

  static bool _same(Set<String> a, Set<String> b) =>
      a.length == b.length && a.containsAll(b);

  /// The items the finished check sends again have arrived.
  Future<void> resentDone() async => _change((state) {
    if (!state.report || state.resent.isEmpty) return;
    state.resent.clear();
    state.report = state.notOnPhone.isNotEmpty || state.notCovered.isNotEmpty;
  });

  /// Puts away what the finished check found.
  Future<void> dismiss() async => _change((state) {
    state.report = false;
    state.resent.clear();
    state.notOnPhone.clear();
    state.notCovered.clear();
  });

  // The device's folder, if it was made since the backup and is gone, would otherwise read
  // as deleted by the person; one that was in the backup was. Asked by itself, and a failure
  // changes nothing: the run then says the folder is gone and offers to make it again.
  Future<void> _forgetLostFolder(RestoredFiles files, int backupTaken) async {
    final devices = await ledger.devices();
    final folder = devices
        .where((d) => d.id == deviceId)
        .firstOrNull
        ?.rootFolderId;
    if (folder == null || !madeAfter(folder, backupTaken)) return;
    try {
      if ((await files.states([folder]))[folder] == ServerFile.gone) {
        await ledger.forgetRootFolder(deviceId, folder);
      }
    } on Object {
      return;
    }
  }

  // Read, changed and written with nothing awaited in between, so that no other change of
  // this state can come between them and be written over.
  RestoreStatus _change(void Function(_State state) change) {
    final devices = _devices();
    final state = _State.parse(devices[deviceId]);
    change(state);
    devices[deviceId] = state.toJson();
    File('${file.path}.tmp')
      ..writeAsStringSync(
        jsonEncode({'version': 1, 'devices': devices}),
        flush: true,
      )
      ..renameSync(file.path);
    return state.status;
  }

  _State _read() => _State.parse(_devices()[deviceId]);

  // A file that cannot be read counts as empty, so a restore is checked again.
  Map<String, Object?> _devices() {
    try {
      if (file.existsSync()) {
        if (jsonDecode(file.readAsStringSync()) case {
          'version': 1,
          'devices': final Map<String, Object?> devices,
        }) {
          return devices;
        }
      }
    } on FormatException {
      // Written anew by the next change.
    }
    return {};
  }
}

final class _State {
  _State({
    Set<String>? seen,
    Set<String>? pending,
    this.cutoff,
    Set<String>? resent,
    Set<String>? notOnPhone,
    Set<String>? notCovered,
    this.askedUpTo,
    Set<String>? waiting,
    this.report = false,
    this.unanswered = false,
    Set<String>? heldUpBy,
  }) : waiting = waiting ?? {},
       heldUpBy = heldUpBy ?? {},
       seen = seen ?? {},
       pending = pending ?? {},
       resent = resent ?? {},
       notOnPhone = notOnPhone ?? {},
       notCovered = notCovered ?? {};

  factory _State.parse(Object? json) {
    if (json is! Map<String, Object?>) return _State();
    Set<String> strings(String name) => switch (json[name]) {
      final List<Object?> list => list.whereType<String>().toSet(),
      _ => {},
    };
    return _State(
      seen: strings('seen'),
      pending: strings('pending'),
      cutoff: switch (json['cutoff']) {
        final int cutoff => cutoff,
        _ => null,
      },
      resent: strings('resent'),
      notOnPhone: strings('notOnPhone'),
      notCovered: strings('notCovered'),
      askedUpTo: switch (json['askedUpTo']) {
        final String id => id,
        _ => null,
      },
      waiting: strings('waiting'),
      report: json['report'] == true,
      unanswered: json['unanswered'] == true,
      heldUpBy: strings('heldUpBy'),
    );
  }

  final Set<String> seen;
  final Set<String> pending;
  int? cutoff;
  final Set<String> resent;
  final Set<String> notOnPhone;
  final Set<String> notCovered;

  /// The last file of the pending check that was asked about, and those up to it that still
  /// wait for an answer.
  String? askedUpTo;
  final Set<String> waiting;
  bool report;
  bool unanswered;
  final Set<String> heldUpBy;

  // An item whose parts ended differently is counted once, as the worst of them.
  RestoreStatus get status => RestoreStatus(
    pending: pending.isNotEmpty,
    restored: pending.isNotEmpty || seen.isNotEmpty,
    resent: resent.difference(notCovered).difference(notOnPhone).length,
    notOnPhone: notOnPhone.length,
    notCovered: notCovered.difference(notOnPhone).length,
    report: report,
    unanswered: unanswered,
    heldUpBy: {...heldUpBy},
  );

  Map<String, Object?> toJson() => {
    'seen': seen.toList(),
    'pending': pending.toList(),
    'cutoff': cutoff,
    'resent': resent.toList(),
    'notOnPhone': notOnPhone.toList(),
    'notCovered': notCovered.toList(),
    'askedUpTo': askedUpTo,
    'waiting': waiting.toList(),
    'report': report,
    'unanswered': unanswered,
    'heldUpBy': heldUpBy.toList(),
  };
}
