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

/// The most UTF-8 bytes a page-made table may have.
const int maxSaveTextBytes = 1024 * 1024;

/// A table a page made is larger than [maxSaveTextBytes].
final class SaveTextTooLarge implements Exception {
  /// Creates the refusal.
  const SaveTextTooLarge();

  @override
  String toString() => 'The table is too large to save';
}

bool _hasUnpairedSurrogate(String text) {
  for (var i = 0; i < text.length; i++) {
    final unit = text.codeUnitAt(i);
    if (unit >= 0xD800 && unit <= 0xDBFF) {
      if (i + 1 >= text.length) return true;
      final next = text.codeUnitAt(i + 1);
      if (next < 0xDC00 || next > 0xDFFF) return true;
      i++;
    } else if (unit >= 0xDC00 && unit <= 0xDFFF) {
      return true;
    }
  }
  return false;
}

/// The UTF-8 bytes of a page-made table, or a refusal for another type,
/// unpaired surrogates or more than [maxSaveTextBytes] bytes. The BOM stays.
List<int> encodeSaveText(String type, String text) {
  if (type != 'text/csv') {
    throw ArgumentError.value(type, 'type', 'Only text/csv is saved');
  }
  if (_hasUnpairedSurrogate(text)) {
    throw ArgumentError('The text has an unpaired surrogate');
  }
  final bytes = utf8.encode(text);
  if (bytes.length > maxSaveTextBytes) throw const SaveTextTooLarge();
  return bytes;
}

/// Saves one Files object, address book or calendar where the person chooses (`ctx.objects.save`).
///
/// The page names an object by global id and nothing else. The saver looks it
/// up for the household, reads its content with the account session into a
/// file in a scratch directory the app owns, shows the platform's dialog on
/// that file and deletes the directory whatever happened. No URL, path, name,
/// token or byte comes from the page, and none goes to it.
///
/// [saveText] saves a table that the page made, by name, `text/csv` type and
/// text: at most [maxSaveTextBytes] bytes of UTF-8, written to a scratch file
/// and offered through the same dialog. The page never names a path.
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
    return _writeAndOffer(name, (target) => _download(id, target, open));
  }

  /// Saves already validated [bytes] of a page-made table under [name] in the
  /// platform's save dialog; false when the person cancelled. The bridge
  /// encodes and validates once before calling this.
  ///
  /// Throws a [StateError] when the session or household changed.
  Future<bool> saveTextBytes({
    required String name,
    required List<int> bytes,
  }) async {
    _stillCurrent();
    final filename = _csvName(name);
    return _writeAndOffer(
      filename,
      (target) => target.writeAsBytes(bytes, flush: true),
    );
  }

  Future<bool> _writeAndOffer(
    String name,
    Future<void> Function(File target) write,
  ) async {
    _stillCurrent();
    final scratch = await dialog.createScratchDirectory();
    try {
      _stillCurrent();
      final target = File('${scratch.path}${Platform.pathSeparator}$name');
      await write(target);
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

/// A page-made table's file name: the last path segment of [title] without
/// controls, text-direction controls, C1 controls or zero-width characters,
/// no leading dots or doubled `.csv`, a prefix for Windows device names, and
/// always ending in `.csv` within 255 bytes.
String _csvName(String? title) {
  var stem = _safeName(title)
      .replaceAll(
        RegExp(
          r'[\u0080-\u009f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]',
        ),
        '',
      )
      .trim();
  if (stem.toLowerCase().endsWith('.csv')) {
    stem = stem.substring(0, stem.length - 4).trim();
  }
  stem = stem.replaceFirst(RegExp(r'^[.\s]+'), '').trim();
  if (stem.isEmpty || stem == '.' || stem == '..') stem = 'file';
  if (RegExp(
    r'^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])$',
    caseSensitive: false,
  ).hasMatch(stem.split('.').first.trim())) {
    stem = '_$stem';
  }
  return _nameWith(stem, '.csv');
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
