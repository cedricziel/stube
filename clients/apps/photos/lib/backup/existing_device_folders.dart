import 'dart:collection' show UnmodifiableMapBase;

import 'package:stube_core/stube_core.dart'
    show
        FilesAnswerMalformed,
        FilesBackupClient,
        FilesNode,
        FilesPathItem,
        SharingAnswerMalformed,
        SharingClient,
        StubeProblem;

import 'device_folder_name.dart';
import 'folder_privacy.dart';

const _photosFolder = 'photos';
const _pageSize = 200;
final _blake3Hex = RegExp(r'^[0-9a-f]{64}$');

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

  /// The folder that was chosen is no longer that folder: gone, renamed, moved out of `Photos`,
  /// or replaced by another folder of the same name. Only for [ExistingDeviceFolderFinder.readHashes].
  changed,
}

/// The folders could not be told: not "there are none".
final class DeviceFoldersUnknown extends ExistingDeviceFolders {
  /// Unknown because of [problem].
  const DeviceFoldersUnknown(this.problem);

  /// What went wrong.
  final DeviceFoldersProblem problem;
}

/// What [ExistingDeviceFolderFinder.readHashes] could tell.
sealed class DeviceFolderHashes {
  const DeviceFolderHashes();
}

/// A file of the chosen folder as Files holds it: its exact global id and its own name, kept
/// together because they are one file's.
final class DeviceFolderFile {
  /// The file [id] named [name] in the folder.
  const DeviceFolderFile({required this.id, required this.name});

  /// The file's Files global id, `stube:files:file:<uuid>`.
  final String id;

  /// The file's name in Files, which is the server's and may differ from any local name.
  final String name;
}

/// The files of the chosen folder, all pages read.
final class DeviceFolderHashesRead extends DeviceFolderHashes {
  /// The [entries] of [folder].
  DeviceFolderHashesRead(
    this.folder,
    this.entries, {
    required this.withoutHash,
    required this.duplicates,
  }) : files = _FileIds(entries);

  /// The folder that was read, as it was chosen.
  final ExistingDeviceFolder folder;

  /// The BLAKE3 of each file (64 lowercase hex characters) to that file: its exact Files global
  /// id and its name there. When several files hold the same content the first one in Files'
  /// listing order (by name) is the one, id and name together, the same file whatever the page
  /// size. There is one index; [files] is a view of it.
  final Map<String, DeviceFolderFile> entries;

  /// The BLAKE3 of each file to its Files global id: [entries] seen as ids only, for what needs
  /// no name.
  final Map<String, String> files;

  /// Files with no hash to match (an external or unavailable file): never matched.
  final int withoutHash;

  /// Files whose content is already named by an earlier file in [files].
  final int duplicates;
}

/// [DeviceFolderHashesRead.entries] as the ids alone, without a second index.
final class _FileIds extends UnmodifiableMapBase<String, String> {
  _FileIds(this._entries);

  final Map<String, DeviceFolderFile> _entries;

  @override
  String? operator [](Object? key) => _entries[key]?.id;

  @override
  Iterable<String> get keys => _entries.keys;

  @override
  int get length => _entries.length;

  @override
  bool containsKey(Object? key) => _entries.containsKey(key);
}

/// The files could not be read: not "the folder holds none", and never a partial map.
final class DeviceFolderHashesUnknown extends DeviceFolderHashes {
  /// Unknown because of [problem].
  const DeviceFolderHashesUnknown(this.problem, {this.wait});

  /// What went wrong.
  final DeviceFoldersProblem problem;

  /// How long the server asked to wait before the files are read again, if it did.
  final Duration? wait;
}

/// The wait a 429 or 503 behind [error] asks for. A 429 is always a wait; a 503 is one only
/// if it says how long.
Duration? serverAskedWait(Object error) {
  if (error is! StubeProblem) return null;
  final asked = error.retryAfter;
  return switch (error.status) {
    429 || 503 when asked != null && asked > Duration.zero => asked,
    429 => const Duration(seconds: 5),
    _ => null,
  };
}

/// What [ExistingDeviceFolderFinder.confirm] could tell.
sealed class DeviceFolderConfirmation {
  const DeviceFolderConfirmation();
}

/// The folder is still the one that was chosen, and private.
final class DeviceFolderConfirmed extends DeviceFolderConfirmation {
  /// [folder] holds up, now.
  const DeviceFolderConfirmed(this.folder);

  /// The folder, as it was chosen.
  final ExistingDeviceFolder folder;
}

/// The folder could not be confirmed.
final class DeviceFolderUnconfirmed extends DeviceFolderConfirmation {
  /// Not confirmed because of [problem].
  const DeviceFolderUnconfirmed(this.problem);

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
  Future<ExistingDeviceFolders> find() =>
      _run(_read, (problem, _) => DeviceFoldersUnknown(problem));

  /// Checks that [chosen] is still the folder that was offered, now, and that it is private:
  /// the check [readHashes] makes before it reads a file, without reading any. A folder is
  /// confirmed only if its id is a direct child of the `Photos` that lies directly in this
  /// account's home root, under the same name (which can be a device name), the path Files gives
  /// for the id is exactly home, that `Photos`, the folder, and nothing on it or above it is
  /// shared ([FolderPrivacy]). Anything else is [DeviceFolderUnconfirmed]: a folder that is gone,
  /// renamed, moved or replaced is [DeviceFoldersProblem.changed], whatever a name says, and a
  /// session that is no longer [isCurrent] is [DeviceFoldersProblem.sessionChanged]. It writes
  /// nothing.
  Future<DeviceFolderConfirmation> confirm(ExistingDeviceFolder chosen) async {
    if (!isCurrent()) {
      return const DeviceFolderUnconfirmed(DeviceFoldersProblem.sessionChanged);
    }
    _privacy.forgetHome();
    try {
      await _confirm(chosen);
      return DeviceFolderConfirmed(chosen);
    } on Object catch (error) {
      return DeviceFolderUnconfirmed(_problemOf(error));
    }
  }

  /// The files of the folder [chosen], with their BLAKE3 and Files ids: the read-only half of
  /// "Continue backup of `<device>`", for the ledger to mark matching local assets done later.
  ///
  /// [chosen] is what [find] offered and the person selected, so the folder is selected by its
  /// **id**. That is what separates it from adopting a folder by name, which stays forbidden:
  /// nothing here looks a folder up by name, and a name alone (or an id that was never offered)
  /// selects nothing. Before any file is read the folder is checked again, now: it is still a
  /// direct subfolder of `Photos`, the one directly in the home root of this account, with the
  /// same id and the same name (else [DeviceFoldersProblem.changed]), and it is private up to the
  /// home root ([FolderPrivacy]; a share or public link is [DeviceFoldersProblem.shared]). Then
  /// every page of its files is read. Anything that cannot be completed, or does not hold up, or
  /// a session that is no longer [isCurrent], is [DeviceFolderHashesUnknown] and no map at all:
  /// a hash is never reported missing because a page was not read.
  ///
  /// It does not bind, register, create or write anything. Binding is a later step that checks
  /// privacy again when it binds and when a run starts.
  Future<DeviceFolderHashes> readHashes(ExistingDeviceFolder chosen) => _run(
    () => _readHashes(chosen),
    (problem, error) => DeviceFolderHashesUnknown(
      problem,
      wait: error == null ? null : serverAskedWait(error),
    ),
  );

  Future<T> _run<T>(
    Future<T> Function() read,
    T Function(DeviceFoldersProblem problem, Object? error) unknown,
  ) async {
    if (!isCurrent()) {
      return unknown(DeviceFoldersProblem.sessionChanged, null);
    }
    _privacy.forgetHome();
    try {
      return await read();
    } on Object catch (error) {
      return unknown(_problemOf(error), error);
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
      _Changed() => DeviceFoldersProblem.changed,
      StubeProblem(status: 429) => DeviceFoldersProblem.unavailable,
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

  Future<DeviceFolderHashesRead> _readHashes(
    ExistingDeviceFolder chosen,
  ) async {
    await _confirm(chosen);
    return _readFiles(chosen);
  }

  Future<void> _confirm(ExistingDeviceFolder chosen) async {
    if (!isDeviceFolderName(chosen.name)) throw const _Changed();
    final home = await _privacy.homeRoot();
    _stillCurrent();
    final photos = await _photos(home);
    if (photos == null) throw const _Changed();
    final stillThere = (await _children(photos)).any(
      (node) =>
          node.kind == 'folder' &&
          node.id == chosen.id &&
          node.name == chosen.name,
    );
    if (!stillThere) throw const _Changed();
    // The chain that is checked private is the chain the folder lies on: home, that `Photos`,
    // the chosen folder under its name. A move or rename since the listing shows here, before
    // any file is read.
    final List<FilesPathItem> path;
    try {
      path = (await _privacy.require(chosen.id)).items;
    } on FolderNotPrivate catch (refused) {
      // The folder was listed a moment ago: if its path says it is gone, it changed.
      if (refused.reason == 'backup-folder-deleted') throw const _Changed();
      rethrow;
    }
    _stillCurrent();
    final shape = [for (final step in path) step.id];
    if (shape.length != 3 ||
        shape[0] != home ||
        shape[1] != photos ||
        shape[2] != chosen.id ||
        path[1].name.toLowerCase() != _photosFolder ||
        path.last.name != chosen.name) {
      throw const _Changed();
    }
  }

  Future<DeviceFolderHashesRead> _readFiles(ExistingDeviceFolder chosen) async {
    // The files go straight into the map, page by page: a household's library is not bounded
    // by a page cutoff, and nothing is kept of a page but what it adds. A failure anywhere ends
    // in no map at all.
    final byHash = <String, DeviceFolderFile>{};
    var withoutHash = 0;
    var duplicates = 0;
    try {
      await _eachChild(chosen.id, (node) {
        if (node.kind != 'file') return;
        final hash = node.blake3;
        if (hash == null) {
          withoutHash++;
        } else if (!_blake3Hex.hasMatch(hash)) {
          throw const _Unverified();
        } else if (byHash.containsKey(hash)) {
          duplicates++;
        } else {
          byHash[hash] = DeviceFolderFile(id: node.id, name: node.name);
        }
      });
    } on StubeProblem catch (problem) {
      // Not found, on any page: the folder is gone since it was listed.
      if (problem.status == 404) throw const _Changed();
      rethrow;
    }
    return DeviceFolderHashesRead(
      chosen,
      Map.unmodifiable(byHash),
      withoutHash: withoutHash,
      duplicates: duplicates,
    );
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

  /// Every child of [folder], all pages, for the listings of folders a household holds few of
  /// (the home folder, `Photos`): kept, each saying it is a child of [folder] and none twice, and
  /// bounded in pages so that a server that never stops is not believed.
  Future<List<FilesNode>> _children(String folder) async {
    final all = <FilesNode>[];
    await _eachChild(folder, all.add, maxPages: _maxPages);
    return all;
  }

  /// Hands every child of [folder] to [visit] page by page, without keeping the pages: each says
  /// it is a child of [folder], none comes twice, and the cursors only move forward (a cursor
  /// that returns, or a next cursor equal to the one just used, ends in [_Unverified]). It stops
  /// only at the page whose `next_cursor` is an explicit null, with no limit on how many pages
  /// that takes unless [maxPages] says so; the session is checked after every page.
  Future<void> _eachChild(
    String folder,
    void Function(FilesNode node) visit, {
    int? maxPages,
  }) async {
    final seen = <String>{};
    final cursors = <String>{};
    String? cursor;
    for (var page = 0; maxPages == null || page < maxPages; page++) {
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
        visit(node);
      }
      cursor = listed.nextCursor;
      if (cursor == null) return;
      if (!cursors.add(cursor)) throw const _Unverified();
    }
    throw const _Unverified();
  }

  void _stillCurrent() {
    if (!isCurrent()) throw const _Unverified();
  }
}

/// The chosen folder is not the chosen folder any more.
final class _Changed implements Exception {
  const _Changed();
}

/// An answer that does not hold up; also thrown to stop reading when the session ended, which
/// [ExistingDeviceFolderFinder.find] then reports as such.
final class _Unverified implements Exception {
  const _Unverified();
}
