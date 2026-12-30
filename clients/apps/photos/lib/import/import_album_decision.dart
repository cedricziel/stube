import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/import_words.dart';
import '../texts/share_words.dart';
import 'album_guard.dart';
import 'album_picker.dart';
import 'destination_rules.dart';
import 'foreground_import.dart';

/// What the progress row needs of the engine for a share paused at the album step (design A25):
/// the engine's own [ForegroundImport.albumHold], [ForegroundImport.ownAlbums],
/// [ForegroundImport.addAnyway], [ForegroundImport.chooseAlbum] and [ForegroundImport.skipAlbum].
/// A source without it shows no album button.
abstract interface class ImportAlbumSource {
  /// What may be decided for [batchId], or null.
  Future<AlbumHold?> albumHold(String batchId);

  /// The own albums the person may add to, or null when they cannot be listed.
  Future<DestinationOffer?> ownAlbums();

  /// Records that the person saw the audience of [shown] and adds anyway.
  Future<bool> addAnyway(String batchId, AlbumListing shown);

  /// Moves the share to [album], after its warning was acknowledged.
  Future<bool> chooseAlbum(String batchId, AlbumListing album);

  /// Ends the album step; the photos stay in the library.
  Future<bool> skipAlbum(String batchId);
}

/// "Add anyway": shows the audience of the album the share names, as the list says now, and returns
/// that listing when the person confirms it, or null. When the list cannot be read it says so, and
/// only an album the list was read without says it is not there.
Future<AlbumListing?> askAddAnyway(
  BuildContext context,
  ImportAlbumSource source,
  AlbumHold hold, {
  void Function(bool working)? working,
}) async {
  DestinationOffer? offer;
  working?.call(true);
  try {
    offer = await source.ownAlbums();
  } on Object {
    offer = null;
  } finally {
    working?.call(false);
  }
  if (!context.mounted) return null;
  final says = ImportWords.of(context);
  final chosen = offer?.choose(hold.albumId);
  if (chosen == null) {
    return _unavailable(context, switch (offer?.listState) {
      AlbumListState.listed => says.albumGone,
      AlbumListState.denied => ShareWords.of(context).albumsDenied,
      _ => ShareWords.of(context).albumsUnavailable,
    });
  }
  return showDialog<AlbumListing>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: Text(says.addAnywayTitle(chosen.listing.name)),
      content: StubeTranslated(
        child: AudienceMessage(offer: offer!, destination: chosen),
      ),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(),
          child: Text(says.cancel),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(chosen.listing),
          child: Text(says.addAnyway),
        ),
      ],
    ),
  );
}

Future<AlbumListing?> _unavailable(BuildContext context, String words) =>
    showDialog<AlbumListing>(
      context: context,
      builder: (dialog) => AlertDialog(
        content: Text(words),
        actions: <Widget>[
          TextButton(
            style: touchTarget(),
            onPressed: () => Navigator.of(dialog).pop(),
            child: Text(ImportWords.of(context).close),
          ),
        ],
      ),
    );

/// "Choose another album": the own albums without the one that failed, each with its warning and
/// the acknowledgement asked again. Returns the album as the list showed it, or null.
Future<AlbumListing?> askAnotherAlbum(
  BuildContext context,
  ImportAlbumSource source,
  AlbumHold hold,
) => showDialog<AlbumListing>(
  context: context,
  builder: (dialog) => StubeTranslated(
    child: _AnotherAlbum(source: source, failed: hold.albumId),
  ),
);

class _AnotherAlbum extends StatefulWidget {
  const _AnotherAlbum({required this.source, required this.failed});

  final ImportAlbumSource source;
  final String failed;

  @override
  State<_AnotherAlbum> createState() => _AnotherAlbumState();
}

class _AnotherAlbumState extends State<_AnotherAlbum> {
  DestinationOffer? _offer;
  bool _broken = false;
  Destination _chosen = const PrivateDestination();
  bool _acknowledged = false;

  @override
  void initState() {
    super.initState();
    _read();
  }

  Future<void> _read() async {
    DestinationOffer? offer;
    try {
      offer = await widget.source.ownAlbums();
    } on Object {
      offer = null;
    }
    if (!mounted) return;
    setState(() {
      _offer = offer;
      _broken = offer == null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final chosen = _chosen;
    final offer = _offer;
    final says = ImportWords.of(context);
    final noOther =
        offer != null &&
        offer.listState == AlbumListState.listed &&
        offer.albums.every((a) => a.id == widget.failed);
    return AlertDialog(
      title: Text(says.anotherAlbum),
      content: SingleChildScrollView(
        child: noOther
            ? Text(says.noOtherAlbum)
            : AlbumPicker(
                offer: _offer,
                broken: _broken,
                destination: chosen,
                acknowledged: _acknowledged,
                without: widget.failed,
                onChoose: (d) => setState(() {
                  _chosen = d;
                  _acknowledged = false;
                }),
                onAcknowledged: (v) => setState(() => _acknowledged = v),
              ),
      ),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(context).pop(),
          child: Text(says.cancel),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: chosen is AlbumDestination && _acknowledged
              ? () => Navigator.of(context).pop(chosen.listing)
              : null,
          child: Text(says.useAlbum),
        ),
      ],
    );
  }
}

/// "Skip the album": asks once, and says the photos stay in the library.
Future<bool> askSkipAlbum(BuildContext context) async {
  final says = ImportWords.of(context);
  final sure = await showDialog<bool>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: Text(says.skipAlbumTitle),
      content: Text(says.skipAlbumNote),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(false),
          child: Text(says.cancel),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(true),
          child: Text(says.skipAlbum),
        ),
      ],
    ),
  );
  return sure ?? false;
}
