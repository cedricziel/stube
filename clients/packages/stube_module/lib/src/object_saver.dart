import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';

import 'contract.dart';
import 'object_opener.dart';

/// The platform's save dialog and the scratch space it reads from.
abstract interface class SaveDialog {
  /// A new, empty directory in the app's own cache. The caller deletes it.
  Future<Directory> createScratchDirectory();

  /// Offers the name of the file at [sourcePath]. Returns false on cancel.
  Future<bool> save({required String sourcePath});
}

/// Saves one Files object, address book or calendar where the person chooses (`ctx.objects.save`).
///
/// The page names an object by global id and nothing else. The saver looks it
/// up for the household, reads its content with the account session into a
/// file in a scratch directory the app owns, shows the platform's dialog on
/// that file and deletes the directory whatever happened. No URL, path, name,
/// token or byte comes from the page, and none goes to it.
final class ObjectSaver {
  /// Creates a saver that looks objects up with [resolve], reads a file's
  /// content with [openContent] (the module-local UUID of the file) and hands
  /// it to [dialog]. Nothing is requested, written or shown once [isCurrent]
  /// is false.
  const ObjectSaver({
    required this.resolve,
    required this.openContent,
    this.openArchive,
    this.openContacts,
    this.openCalendar,
    required this.dialog,
    required this.isCurrent,
  });

  /// Looks up the visible objects among the ids.
  final Future<List<ObjectRef>> Function(List<String> ids) resolve;

  /// Opens the content of the file with module-local UUID `id`.
  final Future<Stream<List<int>>> Function(String id) openContent;

  /// Opens a folder ZIP by module-local UUID when the host supports it.
  final Future<Stream<List<int>>> Function(String id)? openArchive;

  /// Opens the .vcf file of the address book with module-local UUID `id`.
  final Future<Stream<List<int>>> Function(String id)? openContacts;

  /// Opens the .ics file of the calendar with module-local UUID `id`.
  final Future<Stream<List<int>>> Function(String id)? openCalendar;

  /// Where the file goes.
  final SaveDialog dialog;

  /// Whether the session, household and page that asked are still the ones the
  /// app shows.
  final bool Function() isCurrent;

  /// Saves the file, folder ZIP, address book or calendar with global id [id];
  /// false when the person cancelled.
  ///
  /// Throws [ObjectNotFound] when the household cannot see it or its content,
  /// [ObjectNotSavable] when unsupported, and a [StateError] when the
  /// session ended or the household changed on the way. Any other failure is
  /// the caller's to hide.
  Future<bool> save(String id) async {
    _stillCurrent();
    final ObjectRef? object;
    try {
      object = (await resolve([id])).where((r) => r.id == id).firstOrNull;
    } on StubeProblem catch (problem) {
      if (problem.status == 400 &&
          problem.type == 'urn:stube:problem:validation') {
        throw ObjectNotFound(id);
      }
      rethrow;
    }
    _stillCurrent();
    if (object == null) throw ObjectNotFound(id);
    final (open, ending) = switch (object.type) {
      'files/file' when id.startsWith('stube:files:file:') => (openContent, ''),
      'files/folder' when id.startsWith('stube:files:folder:') => (
        openArchive,
        '.zip',
      ),
      'contacts/book' when id.startsWith('stube:contacts:book:') => (
        openContacts,
        '.vcf',
      ),
      'contacts/added' when id.startsWith('stube:contacts:added:') => (
        openContacts,
        '.vcf',
      ),
      'calendar/calendar' when id.startsWith('stube:calendar:calendar:') => (
        openCalendar,
        '.ics',
      ),
      'calendar/added' when id.startsWith('stube:calendar:added:') => (
        openCalendar,
        '.ics',
      ),
      _ => (null, ''),
    };
    if (open == null) throw ObjectNotSavable(id);
    // A person may put a slash in the name of a calendar or an address book.
    final stem = _safeName(
      const {'calendar/added', 'contacts/added'}.contains(object.type)
          ? object.title?.replaceAll(RegExp(r'[/\\]'), '_')
          : object.title,
    );
    final name = ending.isEmpty ? stem : _nameWith(stem, ending);
    final scratch = await dialog.createScratchDirectory();
    try {
      _stillCurrent();
      final target = File('${scratch.path}${Platform.pathSeparator}$name');
      await _download(id, target, open);
      _stillCurrent();
      return await dialog.save(sourcePath: target.path);
    } finally {
      try {
        await scratch.delete(recursive: true);
      } on FileSystemException {
        // The cache is the platform's to clear if a delete fails.
      }
    }
  }

  Future<void> _download(
    String id,
    File target,
    Future<Stream<List<int>>> Function(String) open,
  ) async {
    final Stream<List<int>> body;
    try {
      body = await open(id.split(':').last);
    } on StubeProblem catch (problem) {
      if (problem.status == 403 || problem.status == 404) {
        throw ObjectNotFound(id);
      }
      rethrow;
    }
    final sink = target.openWrite();
    try {
      await sink.addStream(body);
      await sink.close();
    } on Object {
      // The download's own failure matters, not a second one from closing.
      await sink.close().catchError((Object _) {});
      rethrow;
    }
  }

  void _stillCurrent() {
    if (!isCurrent()) throw StateError('The session or household changed');
  }
}

/// Leave room for the extension in a 255-byte cache filename.
String _nameWith(String stem, String ending) {
  final bytes = utf8.encode(stem);
  var end = bytes.length;
  final room = 255 - ending.length;
  if (end > room) {
    end = room;
    while ((bytes[end] & 0xc0) == 0x80) {
      end--;
    }
  }
  return '${utf8.decode(bytes.sublist(0, end))}$ending';
}

/// The last path segment of [title] without control characters, or `file`
/// when nothing usable is left, so a name can never choose a directory.
String _safeName(String? title) {
  final segment = (title ?? '').split(RegExp(r'[\\/]')).last;
  final clean = segment.replaceAll(RegExp(r'[\u0000-\u001f\u007f]'), '').trim();
  return clean.isEmpty || clean == '.' || clean == '..' ? 'file' : clean;
}

/// The content request of one account session, in the form
/// [ObjectSaver] takes: `GET` of [path] through the session's own client, which
/// refreshes an expired token once and ends the account when the server
/// confirms it is revoked.
Future<Stream<List<int>>> Function(String id) sessionContentOpener(
  AccountSession session, {
  required String Function(String id) path,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
}) {
  final household = session.tokens.household;
  bool current() => isCurrent() && session.tokens.household == household;
  final client = StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: current,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
  return (id) async {
    if (!current()) throw StateError('The session or household changed');
    return client.getStream(path(id));
  };
}
