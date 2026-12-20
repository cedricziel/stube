import 'package:stube_core/stube_core.dart'
    show
        FilesAnswerMalformed,
        FilesBackupClient,
        FilesNode,
        SharingAnswerMalformed,
        SharingClient,
        StubeProblem;

import 'device_folder_name.dart';
import 'folder_privacy.dart';

const _photosFolder = 'photos';
const _pageSize = 200;

// A listing is read page by page until the server says it is done; this many pages is far more
// than a household's folders, so a server that never stops is not believed.
const _maxPages = 100;

/// A device folder that already exists: `Photos/<name>` in the account's home space, as Files
/// holds it.
final class ExistingDeviceFolder {
  /// The folder with the global id [id], named [name].
  const ExistingDeviceFolder({required this.id, required this.name});

  /// The folder's Files global id, `stube:files:folder:<uuid>`; it is what a continued backup
  /// would bind, never the name.
  final String id;

  /// The folder's name, which is also a valid device name.
  final String name;
}

/// What [ExistingDeviceFolderFinder.find] could tell.
sealed class ExistingDeviceFolders {
  const ExistingDeviceFolders();
}

/// The device folders of the account that can be continued. An empty [folders] is an answer:
/// everything was read and there is none. It is never what "could not tell" looks like; that is
/// [DeviceFoldersUnknown].
final class DeviceFoldersFound extends ExistingDeviceFolders {
  /// [folders] in the order Files lists them (by name), and how many were [withheld].
  const DeviceFoldersFound(this.folders, {this.withheld = 0});

  /// The folders that may be offered.
  final List<ExistingDeviceFolder> folders;

  /// How many direct subfolders of `Photos` exist but are not offered: shared with anyone or
  /// reachable by a public link, not provably private (the account may not read their sharing),
  /// or named so that no device could be called that.
  final int withheld;
}

/// Why the folders could not be told.
enum DeviceFoldersProblem {
  /// The session ended or another account was chosen while the folders were read. Nothing read
  /// is used.
  sessionChanged,

  /// Files could not be reached or answered with a server error; trying again may work.
  unavailable,

  /// An answer was refused, or was not what Files documents, or did not hold up (a path cut
  /// above `Photos`, a folder that says it lies elsewhere, a listing that repeats itself).
  unverified,

  /// `Photos` or a folder above it is shared or has a public link, so nothing below is private.
  shared,
}

/// The folders could not be told: not "there are none".
final class DeviceFoldersUnknown extends ExistingDeviceFolders {
  /// Unknown because of [problem].
  const DeviceFoldersUnknown(this.problem);

  /// What went wrong.
  final DeviceFoldersProblem problem;
}

/// Finds the devices a person could continue after a reinstall (mobile-apps 17.2): the direct
/// subfolders of `Photos` in the account's own home space. It only reads, and it makes nothing:
/// no `Photos`, no folder, no claim on any of them; continuing is a later, explicit step, and a
/// new name stays the person's other choice whatever this finds.
///
/// It reads through the account's scoped [files] and [sharing] clients. A folder is offered only
/// if it is a direct child of the `Photos` folder that is itself a direct child of the home
/// root (`GET /spaces`, never a name), `Photos` and everything above it up to the home root are
/// private ([FolderPrivacy]), the folder itself has no share and no public link, and its name
/// can be a device name. Every listing is read to its last page. A read that fails, an answer
/// that does not hold up, or a session that is no longer [isCurrent] when an answer arrives gives
/// [DeviceFoldersUnknown]; nothing from a stale session is ever offered.
final class ExistingDeviceFolderFinder {
  /// A finder over [files] and [sharing] of one session; [isCurrent] says whether that session
  /// is still the account's active one.
  ExistingDeviceFolderFinder({
    required this.files,
    required this.sharing,
    required this.isCurrent,
  }) : _privacy = FolderPrivacy(files: files, sharing: sharing);

  /// The account's Files calls.
  final FilesBackupClient files;

  /// The account's questions about who an object is shared with.
  final SharingClient sharing;

  /// Whether the session behind the clients is still the active one.
  final bool Function() isCurrent;

  final FolderPrivacy _privacy;

  /// Reads the folders now.
  Future<ExistingDeviceFolders> find() async {
    if (!isCurrent()) {
      return const DeviceFoldersUnknown(DeviceFoldersProblem.sessionChanged);
    }
    _privacy.forgetHome();
    try {
      return await _read();
    } on Object catch (error) {
      return DeviceFoldersUnknown(_problemOf(error));
    }
  }

  DeviceFoldersProblem _problemOf(Object error) {
    if (!isCurrent()) return DeviceFoldersProblem.sessionChanged;
    return switch (error) {
      FolderNotPrivate(:final reason) =>
        reason == 'backup-folder-shared'
            ? DeviceFoldersProblem.shared
            : DeviceFoldersProblem.unverified,
      FilesAnswerMalformed() ||
      SharingAnswerMalformed() ||
      _Unverified() => DeviceFoldersProblem.unverified,
      StubeProblem(:final status) when status >= 400 && status < 500 =>
        DeviceFoldersProblem.unverified,
      _ => DeviceFoldersProblem.unavailable,
    };
  }

  Future<DeviceFoldersFound> _read() async {
    final home = await _privacy.homeRoot();
    _stillCurrent();
    final photos = await _photos(home);
    if (photos == null) {
      // "None" is only said of a home that is private too: a share or a public link on the
      // home root is no answer a person should hear as "nothing to continue".
      await _privacy.requireUnshared(home);
      _stillCurrent();
      return const DeviceFoldersFound([]);
    }
    await _privacy.require(photos);
    _stillCurrent();

    final offered = <ExistingDeviceFolder>[];
    var withheld = 0;
    for (final node in await _children(photos)) {
      if (node.kind != 'folder') continue;
      if (!isDeviceFolderName(node.name)) {
        withheld++;
        continue;
      }
      try {
        await _privacy.requireUnshared(node.id);
      } on FolderNotPrivate {
        _stillCurrent();
        withheld++;
        continue;
      }
      _stillCurrent();
      offered.add(ExistingDeviceFolder(id: node.id, name: node.name));
    }
    return DeviceFoldersFound(List.unmodifiable(offered), withheld: withheld);
  }

  /// The id of the folder `Photos` directly in [home], matched by name as Files does (folded),
  /// or null when the home folder holds none.
  Future<String?> _photos(String home) async {
    for (final node in await _children(home)) {
      if (node.kind == 'folder' && node.name.toLowerCase() == _photosFolder) {
        return node.id;
      }
    }
    return null;
  }

  /// Every child of [folder], all pages, each saying it is a child of [folder] and none twice.
  Future<List<FilesNode>> _children(String folder) async {
    final all = <FilesNode>[];
    final seen = <String>{};
    final cursors = <String>{};
    String? cursor;
    for (var page = 0; page < _maxPages; page++) {
      final listed = await files.listChildren(
        folder,
        cursor: cursor,
        limit: _pageSize,
      );
      _stillCurrent();
      for (final node in listed.items) {
        if (node.parent != folder || !seen.add(node.id)) {
          throw const _Unverified();
        }
        all.add(node);
      }
      cursor = listed.nextCursor;
      if (cursor == null) return all;
      if (!cursors.add(cursor)) throw const _Unverified();
    }
    throw const _Unverified();
  }

  void _stillCurrent() {
    if (!isCurrent()) throw const _Unverified();
  }
}

/// An answer that does not hold up; also thrown to stop reading when the session ended, which
/// [ExistingDeviceFolderFinder.find] then reports as such.
final class _Unverified implements Exception {
  const _Unverified();
}
