import 'backup_ledger.dart';
import 'library_source.dart';

/// What to do with a resource whose row was scanned and hashed.
sealed class UploadPlan {
  const UploadPlan();
}

/// Upload the content as a new file called [name].
final class UploadAs extends UploadPlan {
  /// Upload under [name].
  const UploadAs(this.name);

  /// The Files name to create.
  final String name;
}

/// The linked file already holds exactly this content (a metadata-only change,
/// or a resource of an edited asset that did not change): send nothing and keep
/// the existing link.
final class AlreadyBackedUp extends UploadPlan {
  /// Nothing to upload.
  const AlreadyBackedUp();
}

/// A file is linked but the content has not been hashed again yet, so an edit
/// cannot be told from a metadata-only change.
final class NotDecidable extends UploadPlan {
  /// Hash the resource first.
  const NotDecidable();
}

/// Decides how [row], the ledger row of [resource], is uploaded. Pure; the
/// engine calls it after hashing.
///
/// Never backed up: the resource's own name. Backed up before: the fresh hash
/// decides. Equal to the linked content: [AlreadyBackedUp]. Different: a new
/// file named `<stem> (edited yyyy-mm-dd).<ext>` with the stem from the
/// source's name (never from `row.fileName`, which may already be an edited
/// name) and the date of the row's modification at the offset [offsetAt] gives
/// for that instant. A link recorded without content identity counts as
/// different content. The default offset is this machine's zone at that
/// instant; its daylight-saving behaviour is not covered by tests, which inject
/// the offset.
UploadPlan uploadPlanFor(
  AssetRow row,
  LibraryResource resource, {
  Duration Function(DateTime instant) offsetAt = _localOffset,
}) {
  if (row.fileId == null) return UploadAs(resource.fileName);
  final fresh = row.blake3;
  if (fresh == null) return const NotDecidable();
  if (fresh == row.fileBlake3 && row.size == row.fileSize) {
    return const AlreadyBackedUp();
  }
  final modifiedAt = DateTime.fromMillisecondsSinceEpoch(
    row.modifiedAt,
    isUtc: true,
  );
  return UploadAs(
    editedName(resource.fileName, modifiedAt, utcOffset: offsetAt(modifiedAt)),
  );
}

Duration _localOffset(DateTime instant) => instant.toLocal().timeZoneOffset;
