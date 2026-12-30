import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:stube_ui/stube_ui.dart';

import '../account_labels.dart';
import '../backup/account_scope.dart';
import '../texts/en.dart';
import '../texts/photos_texts.dart';
import 'album_guard.dart';
import 'share_snapshot.dart';

/// What the app knows of one signed-in account, as the feed needs it: plain values, so the feed
/// is tested without a session.
final class SnapshotAccountInput {
  /// An account [scope] on the server [origin].
  const SnapshotAccountInput({
    required this.scope,
    required this.origin,
    this.household,
    this.signInId,
    this.name,
    this.email,
    this.language,
    this.says = const EnglishPhotosTexts(),
  });

  /// The server and account the app binds a share to.
  final AccountScope scope;

  /// The canonical origin of the server, for the label.
  final String origin;

  /// The household the account is bound to now, or null while it is not known (or the server
  /// ended the session).
  final String? household;

  /// The record's random name of this sign-in (`AccountRecord.signInId`): kept with the sign-in,
  /// so a token refresh or a restart does not change it and a new sign-in does. Never a token.
  final String? signInId;

  /// The saved display name, for the label.
  final String? name;

  /// The saved email, which the label shows only to tell two accounts apart.
  final String? email;

  /// The tag of the language the person chose for this account, or null for the phone's.
  final String? language;

  /// The words the account is named in: its language, else the phone's.
  final PhotosTexts says;
}

/// What the Share extension is told of a sign-in: a one-way name of [signInId], so the folder the
/// extension reads never holds the record's own id. Null when the record has none.
String? shareSignInId(String? signInId) => signInId == null || signInId.isEmpty
    ? null
    : sha256
          .convert(utf8.encode('stube-photos-share-sign-in\u0000$signInId'))
          .toString();

/// Keeps the App Group snapshot of the iPhone Share extension in step with the app (design D8,
/// D14): [refresh] after anything that moves who can share, [forget] at a sign-out.
///
/// It reads nothing itself: the app hands it the signed-in accounts and the active one each time.
/// The albums of the active account are listed at most every [albumsEvery] and in a second write,
/// so a slow server never holds the first one back; a list that fails leaves the albums as last
/// seen.
final class ShareSnapshotFeed {
  /// A feed over [publisher].
  ShareSnapshotFeed({
    required this._publisher,
    DateTime Function()? now,
    this.albumsEvery = const Duration(minutes: 10),
  }) : _now = now ?? (() => DateTime.now().toUtc());

  final SnapshotPublisher _publisher;
  final DateTime Function() _now;

  /// How long an account's album list is kept before it is asked for again.
  final Duration albumsEvery;

  final Map<(AccountScope, String), DateTime> _albumsAt = {};
  var _epoch = 0;
  var _listing = false;

  /// Writes the snapshot for [accounts], the signed-in ones, with [active] in front and
  /// [photosModuleOn] of the active account's server. [albums] lists the active account's own
  /// albums now; it is called only when its household is known and the last list is old. Never
  /// throws.
  Future<void> refresh({
    required List<SnapshotAccountInput> accounts,
    required AccountScope? active,
    bool photosModuleOn = true,
    Future<List<AlbumListing>> Function()? albums,
  }) async {
    final epoch = ++_epoch;
    try {
      final entries = _entriesOf(accounts);
      await _publisher.publish(
        accounts: entries,
        active: active,
        photosModuleOn: photosModuleOn,
      );
      if (albums == null || active == null || _listing) return;
      final index = accounts.indexWhere((a) => a.scope == active);
      final household = index < 0 ? null : accounts[index].household;
      if (household == null) return;
      final key = (active, household);
      final at = _albumsAt[key];
      if (at != null && _now().difference(at) < albumsEvery) return;
      _listing = true;
      try {
        final seen = _now();
        final listed = await albums();
        // Anything that moved meanwhile (a sign-out above all) owns the next write.
        if (epoch != _epoch) return;
        _albumsAt[key] = seen;
        await _publisher.publish(
          accounts: [
            for (var i = 0; i < entries.length; i++)
              i == index
                  ? SnapshotEntry(
                      scope: entries[i].scope,
                      household: entries[i].household,
                      signIn: entries[i].signIn,
                      label: entries[i].label,
                      language: entries[i].language,
                      albums: snapshotAlbumsOf(listed, seen),
                    )
                  : entries[i],
          ],
          active: active,
          photosModuleOn: photosModuleOn,
        );
      } finally {
        _listing = false;
      }
    } on Object {
      // The app goes on without a snapshot; the extension then asks the person to open the app.
    }
  }

  /// Takes [scope] out of the snapshot, a sign-out. [SnapshotForgotten.stillThere] says the file
  /// could not be changed; the next [refresh], which no longer lists the account, writes it out as
  /// soon as the file can be written.
  Future<SnapshotForgotten> forget(AccountScope scope) async {
    _epoch++;
    _albumsAt.removeWhere((key, _) => key.$1 == scope);
    try {
      return await _publisher.forget(scope);
    } on Object {
      return SnapshotForgotten.stillThere;
    }
  }

  List<SnapshotEntry> _entriesOf(List<SnapshotAccountInput> accounts) {
    final labels = buildAccountLabels([
      for (final a in accounts)
        (name: a.name, email: a.email, origin: a.origin),
    ], compose: const EnglishPhotosTexts().accountOn);
    // Accounts that read alike are worded alike, so the extension still asks which is meant.
    String worded(int i) {
      final label = labels[i];
      final says =
          accounts[labels.indexWhere((other) => other.label == label.label)]
              .says;
      return says.accountOn(
        label.name.isEmpty ? says.unnamedAccount : label.name,
        shownAddress(Uri.parse(accounts[i].origin)),
        label.email,
      );
    }

    return [
      for (var i = 0; i < accounts.length; i++)
        SnapshotEntry(
          scope: accounts[i].scope,
          household: _blank(accounts[i].household),
          signIn: shareSignInId(accounts[i].signInId),
          label: worded(i),
          language: accounts[i].language,
        ),
    ];
  }

  static String? _blank(String? value) =>
      value == null || value.trim().isEmpty ? null : value;
}
