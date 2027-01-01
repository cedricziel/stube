import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';
import 'photos_album_cover_slot.dart';
import 'photos_library_thumbnail_loader.dart';
import 'texts/people_words.dart';

/// Reads the pictures of faces that the account of [session] sees.
PhotosLibraryThumbnailLoader personFaceLoader({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  DateTime Function()? now,
}) {
  final pictures = OwnerAlbumContentsClient(
    session: session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    // Nobody asked for a picture, so it never ends the session.
    onAuthenticationFailure: (_) async {},
  );
  return PhotosLibraryThumbnailLoader(
    accountKey: session.record.accountId,
    fetch:
        ({
          required assetId,
          required thumbV,
          required transfer,
          required canSendRequest,
        }) => pictures.getFaceThumbnail(
          faceId: assetId,
          transfer: transfer,
          canSendRequest: canSendRequest,
          isFresh: isCurrent,
        ),
    now: now,
  );
}

/// The round picture of one face.
class FacePicture extends StatelessWidget {
  /// Shows the face with the global id [face], which [loader] reads, [size] wide.
  const FacePicture({
    required this.face,
    required this.loader,
    required this.size,
    super.key,
  });

  /// Whose picture.
  final String face;

  /// Where the picture comes from, as from [personFaceLoader].
  final PhotosLibraryThumbnailLoader loader;

  /// How wide and high the picture is.
  final double size;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: PhotosAlbumCoverSlot(
      loader: loader,
      item: PhotosTimelineBucketItem(
        archived: false,
        favourite: false,
        hasMotion: false,
        id: face,
        kind: 'image',
        takenLocal: '',
        thumbV: '',
      ),
      waiting: false,
      builder: (_, image) =>
          ClipOval(child: PhotosAlbumCover.fill(image: image)),
    ),
  );
}

/// The round picture of a person over their name, or over the question who they are.
class PersonFace extends StatelessWidget {
  /// Shows [person], whose face [loader] reads, [size] wide.
  const PersonFace({
    required this.person,
    required this.loader,
    required this.size,
    this.lines = 2,
    super.key,
  });

  /// Who.
  final PhotosPerson person;

  /// Where the picture comes from, as from [personFaceLoader].
  final PhotosLibraryThumbnailLoader loader;

  /// How wide and high the picture is.
  final double size;

  /// The most lines of the name; null shows all of it.
  final int? lines;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      children: [
        FacePicture(face: person.cover.face, loader: loader, size: size),
        SizedBox(height: theme.extension<StubeTokens>()!.space2),
        Text(
          person.name ?? PeopleWords.of(context).unnamed,
          maxLines: lines,
          overflow: lines == null ? null : TextOverflow.ellipsis,
          textAlign: TextAlign.center,
          style: theme.textTheme.titleSmall,
        ),
      ],
    );
  }
}
