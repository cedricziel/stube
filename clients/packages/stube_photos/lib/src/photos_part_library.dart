import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import 'photos_library_month_loader.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_send_copy.dart';

/// Some photos of the library by month, such as those of one person or one place, on a page of
/// their own.
class PhotosPartLibrary extends StatefulWidget {
  /// Creates the photos that [readMonths] and [readMonth] ask for.
  const PhotosPartLibrary({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.readMonths,
    required this.readMonth,
    this.onSignInAgain,
    this.copies,
    this.now,
    this.onNotThisPerson,
    this.refreshRequest = 0,
    super.key,
  });

  /// The account that looks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Reads which months have such photos.
  final Future<PhotosTimelineBucketList> Function(
    OwnerAlbumContentsClient photos,
  )
  readMonths;

  /// Reads those of one month.
  final Future<PhotosTimelineBucketContents> Function(
    OwnerAlbumContentsClient photos,
    String key,
  )
  readMonth;

  /// Asks the person to sign in again from the photos here.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Where the page reads the time.
  final DateTime Function()? now;

  /// See [PhotosLibraryScreen.onNotThisPerson].
  final Future<bool> Function(List<String> assets)? onNotThisPerson;

  /// Incremented when the photos may have changed.
  final int refreshRequest;

  @override
  State<PhotosPartLibrary> createState() => _PhotosPartLibraryState();
}

class _PhotosPartLibraryState extends State<PhotosPartLibrary> {
  int _generation = 0;

  bool get _current => mounted && widget.isCurrent();

  late final _photos = _client(() => _current);

  /// The photos end no session by themselves: the page offers to sign in again.
  OwnerAlbumContentsClient _client(bool Function() isCurrent) =>
      OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        endSessionOnAuthenticationFailure: false,
      );

  @override
  Widget build(BuildContext context) => PhotosLibraryScreen(
    session: widget.session,
    createLoader: (_) => PhotosLibraryMonthLoader(
      readBuckets: () => widget.readMonths(_photos),
      readMonth: (key) => widget.readMonth(_photos, key),
      isSessionCurrent: () => _current,
      refreshGeneration: () => _generation,
    ),
    isSessionActive: (_) => _current,
    createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => _photos.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
      now: widget.now,
    ),
    createPreviewClient: ({required session, required isCurrent}) =>
        _client(() => _current && isCurrent()),
    sendCopy: widget.copies,
    keepsContent: true,
    now: widget.now,
    onNotThisPerson: widget.onNotThisPerson,
    refreshRequest: widget.refreshRequest,
    onRefreshStarted: () => _generation++,
    onDestinationVisibilityChanged: (visible) {
      if (!visible) _generation++;
    },
    onReauthenticate: () => unawaited(
      (widget.onSignInAgain ?? widget.onAuthenticationFailure)(widget.session),
    ),
  );
}
