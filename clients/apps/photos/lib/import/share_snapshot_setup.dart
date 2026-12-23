import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'album_guard.dart' show AlbumListing;
import 'share_snapshot.dart' show FileSnapshotStore, SnapshotPublisher;
import 'share_snapshot_feed.dart';

/// What arms the App Group snapshot the iPhone Share extension reads (photos-share-import 5.2).
///
/// Without a setup the app writes no snapshot and asks nothing of the server for it: that is how
/// every test and every platform without the extension runs.
final class ShareSnapshotSetup {
  /// A setup over [feed]; [listAlbums] stands in for the real album list in a test.
  const ShareSnapshotSetup({required this.feed, this.listAlbums});

  /// Keeps the snapshot in step with the app.
  final ShareSnapshotFeed feed;

  /// The caller's own albums on [session]'s server; the app's own client when null. [isCurrent]
  /// says whether the session is still the one in front.
  final Future<List<AlbumListing>> Function(
    AccountSession session,
    bool Function() isCurrent,
  )?
  listAlbums;
}

/// What the shipped app arms on [platform]: on iOS the feed over the App Group file (the runner
/// answers no folder in a build without the group, and then nothing is written). Every other
/// platform has no extension to feed.
ShareSnapshotSetup? shareSnapshotFor(TargetPlatform platform) =>
    platform == TargetPlatform.iOS
    ? ShareSnapshotSetup(
        feed: ShareSnapshotFeed(
          publisher: SnapshotPublisher(store: FileSnapshotStore.onDevice()),
        ),
      )
    : null;
