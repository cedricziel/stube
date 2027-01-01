import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/library_words.dart';

/// What can be done with selected photos.
enum PhotosSelectionKind {
  /// Sends them to another app.
  share(Icons.share_outlined),

  /// Puts them into an album.
  addToAlbum(Icons.add_to_photos_outlined),

  /// Takes them out of the album.
  removeFromAlbum(Icons.remove_circle_outline),

  /// Says that they show somebody else than the person whose page it is.
  notThisPerson(Icons.person_off_outlined),

  /// Saves them as a ZIP, where a panel asks for the place.
  saveZip(Icons.download_outlined),

  /// Saves them as a ZIP through the phone's Files.
  saveZipToFiles(Icons.download_outlined);

  const PhotosSelectionKind(this.icon);

  /// Its icon.
  final IconData icon;
}

/// [kind] as the row at the bottom shows it, in the words [says].
StubeSelectionAction photosSelectionAction(
  PhotosSelectionKind kind,
  VoidCallback? run,
  LibraryWords says,
) => StubeSelectionAction(
  label: says.action(kind),
  visibleLabel: says.actionShown(kind),
  shortLabel: says.actionShort(kind),
  icon: kind.icon,
  onPressed: run,
);
