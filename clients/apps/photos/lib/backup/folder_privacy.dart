import 'package:stube_core/stube_core.dart'
    show
        FilesAnswerMalformed,
        FilesBackupClient,
        FilesPath,
        ObjectSharing,
        SharingAnswerMalformed,
        SharingClient,
        StubeProblem;

/// A folder could not be told private, as the reason code backup pauses with:
/// `backup-folder-deleted`, `backup-folder-unverified` or `backup-folder-shared`.
final class FolderNotPrivate implements Exception {
  /// Refused for [reason].
  const FolderNotPrivate(this.reason);

  /// The problem code.
  final String reason;

  @override
  String toString() => 'FolderNotPrivate($reason)';
}

/// The private-folder check of the device backup (mobile-apps design D6), over the account's
/// own Files and sharing clients: nothing may be shared on a folder or on any folder above it up
/// to the root of the account's own home space, that root included, because a share or a public
/// link there reaches every file below. Only reads.
final class FolderPrivacy {
  /// The check over [files] and [sharing], both of one account's session.
  FolderPrivacy({required this.files, required this.sharing});

  /// The account's Files calls.
  final FilesBackupClient files;

  /// The account's questions about who an object is shared with.
  final SharingClient sharing;

  String? _homeRoot;

  /// Asks for the home root again at the next check (the id `GET /spaces` names).
  void forgetHome() => _homeRoot = null;

  /// The root folder of the account's own home space (`GET /spaces`), asked once until
  /// [forgetHome]. A space listing that is refused or malformed is `backup-folder-unverified`.
  Future<String> homeRoot() async {
    try {
      return _homeRoot ??= await files.homeRoot();
    } on StubeProblem catch (problem) {
      if (problem.status == 403 || problem.status == 404) {
        throw const FolderNotPrivate('backup-folder-unverified');
      }
      rethrow;
    } on FilesAnswerMalformed {
      throw const FolderNotPrivate('backup-folder-unverified');
    }
  }

  /// Completes only if every step from the home root down to [folder] was read and held no
  /// share. Anything that cannot be told fails the same way, so "private" is only ever a
  /// positive answer: a folder that is gone ([FolderNotPrivate] `backup-folder-deleted`), a
  /// path that does not start at the home root (the id `GET /spaces` names, not a folder that
  /// merely looks like a root), an answer that is not the documented shape, and a step the
  /// account may not ask about (`backup-folder-unverified`). A share or public link anywhere on
  /// the chain is `backup-folder-shared`. Other failures (network, server) are thrown as they
  /// are. Returns the chain that was checked, so a caller that also needs to know where the
  /// folder lies reads it from this one answer and not from another.
  Future<FilesPath> require(String folder) async {
    final FilesPath path;
    try {
      path = await files.nodePath(folder);
    } on StubeProblem catch (problem) {
      if (problem.status == 404) {
        throw const FolderNotPrivate('backup-folder-deleted');
      }
      if (problem.status == 403) {
        throw const FolderNotPrivate('backup-folder-unverified');
      }
      rethrow;
    } on FilesAnswerMalformed {
      throw const FolderNotPrivate('backup-folder-unverified');
    }
    final home = await homeRoot();
    // The chain has to reach the root of the account's own home space: a cut path, and a
    // path that ends at the root of another space (shared, handed-over), say nothing about
    // who can see what is above.
    if (!path.startsAt(home) || path.items.last.kind != 'folder') {
      throw const FolderNotPrivate('backup-folder-unverified');
    }
    for (final step in path.items) {
      await requireUnshared(step.id);
    }
    return path;
  }

  /// Completes only if nothing is shared on the object [id] itself (no share role, no public
  /// link). The caller owns the chain above it; see [require]. A failure to tell is
  /// `backup-folder-unverified`.
  Future<void> requireUnshared(String id) async {
    final ObjectSharing found;
    try {
      found = await sharing.of(id);
    } on StubeProblem catch (problem) {
      if (problem.status == 403 || problem.status == 404) {
        throw const FolderNotPrivate('backup-folder-unverified');
      }
      rethrow;
    } on SharingAnswerMalformed {
      throw const FolderNotPrivate('backup-folder-unverified');
    }
    if (found.shared) throw const FolderNotPrivate('backup-folder-shared');
  }
}
