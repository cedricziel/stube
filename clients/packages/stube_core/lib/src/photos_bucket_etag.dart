import 'package:stube_api/stube_api.dart';

final _etags = Expando<String>('photos timeline bucket etag');

/// The validator the server sent with [contents] itself, without quotes, or
/// null when it is not known. It can differ from the one the month index gave:
/// the month may have changed between the two reads.
String? photosTimelineBucketEtag(PhotosTimelineBucketContents contents) =>
    _etags[contents];

/// Remembers [header], an `ETag` value, as the validator of [contents].
void tagPhotosTimelineBucket(
  PhotosTimelineBucketContents contents,
  String? header,
) {
  if (header == null) return;
  final tag = header.replaceFirst('W/', '').replaceAll('"', '');
  if (tag.isNotEmpty) _etags[contents] = tag;
}
