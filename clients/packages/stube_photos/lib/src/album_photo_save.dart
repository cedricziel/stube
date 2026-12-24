import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_send_copy.dart';
import 'photos_send_copy_panel.dart';

/// "Save to device" for one photo opened from an album, for its owner and for people the album is
/// shared with.
///
/// Key it by the photo: leaving the photo cancels a download that has not reached the device yet.
class AlbumPhotoSave extends StatefulWidget {
  /// Creates the action for the photo [assetId].
  const AlbumPhotoSave({
    required this.assetId,
    required this.service,
    required this.session,
    required this.createClient,
    required this.isCurrent,
    required this.onSignInRequired,
    this.enabled = true,
    this.hasMotion = false,
    super.key,
  });

  /// The global id of the photo.
  final String assetId;

  /// Fetches the original and hands it to the device; it must have a saver.
  final PhotosSendCopyService service;

  /// The account that sees the photo.
  final AccountSession session;

  /// Builds the client that fetches the original. It must not end the session by itself.
  final OwnerAlbumContentsClient Function({
    required AccountSession session,
    required bool Function() isCurrent,
  })
  createClient;

  /// Whether the photo is still the one shown, and its account the active one.
  final bool Function() isCurrent;

  /// Called when the server asks the account to sign in again.
  final VoidCallback onSignInRequired;

  /// Whether a save may start now.
  final bool enabled;

  /// Whether the photo has a motion clip, which the save takes along.
  final bool hasMotion;

  @override
  State<AlbumPhotoSave> createState() => _AlbumPhotoSaveState();
}

class _AlbumPhotoSaveState extends State<AlbumPhotoSave> {
  late final _copy = PhotosSendCopyController(
    service: widget.service,
    session: widget.session,
    createClient: widget.createClient,
    onSignInRequired: () => widget.onSignInRequired(),
  );

  @override
  void dispose() {
    _copy.dispose();
    super.dispose();
  }

  void _ask() => _copy.ask(
    action: PhotosCopyAction.save,
    savedBefore: widget.service.hasSaved(widget.session, widget.assetId),
    hasMotion: widget.hasMotion,
  );

  void _confirm() => unawaited(
    _copy.confirm(
      assetId: widget.assetId,
      isCurrent: () => mounted && widget.isCurrent(),
    ),
  );

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ListenableBuilder(
        listenable: _copy,
        builder: (context, _) => TextButton.icon(
          onPressed: widget.enabled && !_copy.busy ? _ask : null,
          icon: const StubeIcon('download'),
          label: const Text('Save to device'),
        ),
      ),
      PhotosSendCopyPanel(controller: _copy, onConfirm: _confirm),
    ],
  );
}
