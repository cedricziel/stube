import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_month_loader.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_send_copy.dart';

/// The Photos module as a native module for the General app (mobile-apps task 21.2a).
///
/// One instance is built for one account session and the household that session was bound to.
/// [build] shows the household's [PhotosLibraryScreen] only for a context that names that account
/// and household and has not ended; every read goes through [session] and stops being current the
/// moment the context ends or the session's household changes, so a late answer shows nothing.
final class PhotosNativeModule implements NativeModule {
  /// Creates the module for [session], reading through [httpClient].
  ///
  /// [onSignInAgain] starts sign-in again when the library says the token no longer reads photos.
  PhotosNativeModule({
    required this.session,
    required this.httpClient,
    this.onSignInAgain,
    this.sendCopy,
  }) : householdId = session.tokens.household;

  /// The account whose library is shown.
  final AccountSession session;

  /// The household the session was bound to when the module was made, or null for a token that
  /// names none; such a module shows nothing.
  final String? householdId;

  /// The transport every read uses.
  final http.Client httpClient;

  /// Asked for when the person has to sign in again to read the library.
  final VoidCallback? onSignInAgain;

  /// Enables the shared viewer's copy actions when supplied by the app.
  final PhotosSendCopyService? sendCopy;

  @override
  String get id => 'photos';

  @override
  String get contract => '^1';

  @override
  Widget build(BuildContext context, NativeModuleContext ctx) =>
      _PhotosLibraryHost(key: ValueKey(ctx), module: this, ctx: ctx);

  bool _belongsTo(NativeModuleContext ctx) =>
      householdId != null &&
      ctx.module.id == id &&
      ctx.session.accountId == session.record.accountId &&
      ctx.session.householdId == householdId &&
      session.tokens.household == householdId;
}

class _PhotosLibraryHost extends StatefulWidget {
  const _PhotosLibraryHost({
    required this.module,
    required this.ctx,
    super.key,
  });

  final PhotosNativeModule module;
  final NativeModuleContext ctx;

  @override
  State<_PhotosLibraryHost> createState() => _PhotosLibraryHostState();
}

class _PhotosLibraryHostState extends State<_PhotosLibraryHost> {
  var _ended = false;

  /// True once a context that was already over when it arrived has had its say, so the library
  /// never starts a read for it.
  var _armed = false;
  var _generation = 0;

  PhotosNativeModule get _module => widget.module;

  AccountSession get _session => _module.session;

  bool get _live =>
      !_ended &&
      _module._belongsTo(widget.ctx) &&
      _session.tokens.household == _module.householdId;

  @override
  void initState() {
    super.initState();
    unawaited(
      widget.ctx.disposed.then((_) {
        _ended = true;
        if (mounted) setState(() {});
      }),
    );
    scheduleMicrotask(() {
      if (!mounted || _ended) return;
      setState(() => _armed = true);
    });
  }

  @override
  Widget build(BuildContext context) {
    if (_ended || !_armed) return const SizedBox.shrink();
    if (!_module._belongsTo(widget.ctx)) {
      return const StubeEmptyState(
        title: "Photos wasn't opened",
        icon: 'error',
        description:
            'This page belongs to another account or household than the one '
            'signed in, so nothing was loaded.',
      );
    }
    final session = _session;
    final client = PhotosLibraryClient(
      session: session,
      httpClient: _module.httpClient,
      isCurrent: () => _live,
      refreshGeneration: () => _generation,
    );
    return PhotosLibraryScreen(
      sendCopy: _module.sendCopy,
      session: session,
      createLoader: (active) => PhotosLibraryMonthLoader(
        readBuckets: client.listTimelineBuckets,
        readMonth: (key) => client.getTimelineBucket(key: key),
        isSessionCurrent: () => identical(active, session) && _live,
        refreshGeneration: () => _generation,
      ),
      isSessionActive: (active) => identical(active, session) && _live,
      createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
        accountKey: active.record.accountId,
        fetch:
            ({
              required assetId,
              required thumbV,
              required transfer,
              required canSendRequest,
            }) => client.getAssetThumbnail(
              assetId: assetId,
              thumbV: thumbV,
              transfer: transfer,
              canSendRequest: canSendRequest,
            ),
      ),
      createPreviewClient: ({required session, required isCurrent}) =>
          OwnerAlbumContentsClient(
            session: session,
            httpClient: _module.httpClient,
            isCurrent: () => _live && isCurrent(),
            onAuthenticationFailure: (_) async {},
            endSessionOnAuthenticationFailure: false,
          ),
      onRefreshStarted: () => _generation++,
      onDestinationVisibilityChanged: (visible) {
        if (!visible) _generation++;
      },
      onReauthenticate: _module.onSignInAgain,
    );
  }
}
