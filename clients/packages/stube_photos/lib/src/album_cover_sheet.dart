import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';
import 'texts/album_page_words.dart';
import 'texts/album_words.dart';

/// Shows an album's cover now and after choosing [assetId], and saves the choice.
///
/// The album is read when the sheet opens, and again after a failure, so the save is
/// conditional on what the owner sees. [onSaved] gets what was read and what the server
/// answered, also when the sheet was closed while saving.
class AlbumCoverSheet extends StatefulWidget {
  /// Creates the sheet for the photo or video [assetId] of the album [title].
  const AlbumCoverSheet({
    required this.title,
    required this.assetId,
    required this.shared,
    required this.read,
    required this.save,
    required this.pictureOf,
    required this.pictures,
    required this.onSaved,
    required this.onRetryAfter,
    super.key,
  });

  /// The album's name.
  final String title;

  /// The photo or video to show the album with.
  final String assetId;

  /// Whether other people see the album.
  final bool shared;

  /// Reads the album.
  final Future<PhotosAlbum> Function() read;

  /// Saves the cover at the revision read; null returns to the newest photo.
  final Future<PhotosAlbum> Function(int revision, String? cover) save;

  /// The picture of an asset, once it is read.
  final ImageProvider? Function(String? assetId) pictureOf;

  /// Says when [pictureOf] may have a new answer.
  final Listenable pictures;

  /// Called after the server took the change.
  final void Function(PhotosAlbum before, PhotosAlbum after) onSaved;

  /// Passes on a pause the server asked for.
  final ValueChanged<Duration> onRetryAfter;

  @override
  State<AlbumCoverSheet> createState() => _AlbumCoverSheetState();
}

class _AlbumCoverSheetState extends State<AlbumCoverSheet> {
  PhotosAlbum? _album;
  String Function(AlbumPageWords says)? _error;
  bool _saving = false;

  /// What the last save asked for, which "Try again" asks for again.
  late String? _asked = widget.assetId;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    try {
      final album = await widget.read();
      if (mounted) setState(() => _album = album);
    } on Object catch (error) {
      _failed(error);
    }
  }

  void _failed(Object error) {
    final problem = error is StubeProblem ? error : null;
    final wait = problem?.retryAfter;
    if (wait != null && wait > Duration.zero) widget.onRetryAfter(wait);
    if (!mounted) return;
    setState(() {
      _saving = false;
      _error = (says) => says.coverNotSet(problem);
    });
  }

  Future<void> _save(String? cover) async {
    final onSaved = widget.onSaved;
    final save = widget.save;
    final reread = _error != null;
    setState(() {
      _asked = cover;
      _saving = true;
      _error = null;
    });
    try {
      var before = _album;
      if (before == null || reread) {
        before = await widget.read();
        if (mounted) setState(() => _album = before);
      }
      // Closed in the meantime: nothing was asked of the server yet.
      if (!mounted) return;
      final after = await save(before.revision, cover);
      onSaved(before, after);
      if (mounted) Navigator.of(context).pop();
    } on Object catch (error) {
      _failed(error);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final muted = text.bodyMedium?.copyWith(
      color: Theme.of(context).colorScheme.onSurfaceVariant,
    );
    final says = AlbumPageWords.of(context);
    final list = AlbumWords.of(context);
    final album = _album;
    // A server that does not say whether the cover was chosen is not guessed about.
    final isChosen =
        album?.coverChosen == true && album?.cover == widget.assetId;
    Widget picture(String label, String? id) => Flexible(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: PhotosAlbumCover.side * 3),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListenableBuilder(
              listenable: widget.pictures,
              builder: (context, _) =>
                  PhotosAlbumCover.fill(image: widget.pictureOf(id)),
            ),
            SizedBox(height: tokens.space1),
            Text(label, style: muted),
          ],
        ),
      ),
    );
    return PopScope<void>(
      canPop: !_saving,
      child: SingleChildScrollView(
        padding: EdgeInsets.all(tokens.space4),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Semantics(
              header: true,
              child: Text(says.setCover, style: text.titleLarge),
            ),
            Text(widget.title, style: muted),
            SizedBox(height: tokens.space4),
            Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                picture(says.coverNow, album?.cover),
                Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space3),
                  child: const ExcludeSemantics(
                    child: Icon(Icons.arrow_forward),
                  ),
                ),
                picture(says.coverAfter, widget.assetId),
              ],
            ),
            if (widget.shared) ...[
              SizedBox(height: tokens.space4),
              Text(says.coverSeenByAll),
            ],
            if (_error case final error?) ...[
              SizedBox(height: tokens.space4),
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(message: error(says)),
              ),
            ],
            SizedBox(height: tokens.space4),
            Wrap(
              alignment: WrapAlignment.end,
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                if (isChosen)
                  TextButton(
                    style: touchTarget(),
                    onPressed: _saving ? null : () => _save(null),
                    child: Text(says.useNewest),
                  ),
                TextButton(
                  style: touchTarget(),
                  onPressed: _saving ? null : () => Navigator.of(context).pop(),
                  child: Text(list.cancel),
                ),
                FilledButton(
                  style: touchTarget(),
                  onPressed: _saving
                      ? null
                      : _error != null
                      ? () => _save(_asked)
                      : album == null || isChosen
                      ? null
                      : () => _save(widget.assetId),
                  child: Text(
                    _error != null
                        ? list.tryAgain
                        : isChosen
                        ? says.isCover
                        : says.makeCover,
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
