import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';

/// Why a pasted link was not opened (mobile-apps task 26.1a).
enum FilesLinkRefusal {
  /// Nothing was pasted.
  empty,

  /// The text is not one web address.
  notALink,

  /// The address carries a sign-in or is not served the way the server is.
  unsafe,

  /// The address belongs to another server.
  otherServer,

  /// A Stube link, but not a Files folder or file.
  notFiles,

  /// A Files address that is not a canonical folder or file link.
  notCanonical,

  /// Files is not turned on for the household.
  filesOff,

  /// This server's Files has no web interface the app can show, or does not open this kind of
  /// link.
  filesUnsupported,

  /// The session may not read Files in the household.
  denied,

  /// The household cannot see the folder or file: it does not exist or is not shared with this
  /// account, or it belongs to another household. The server answers all of these alike.
  notFound,

  /// The server or the network did not answer.
  unavailable,

  /// The server no longer accepts the account's sign-in.
  signInAgain,
}

/// A Files folder or file link that passed every check that needs no server.
final class FilesLink {
  const FilesLink._({required this.kind, required this.id});

  /// `folder` or `file`.
  final String kind;

  /// The global id, `stube:files:<kind>:<uuid>`.
  final String id;

  /// The module-qualified route of the manifest, `/files/folder/<id>`.
  String get route => '/files/$kind/$id';

  /// The route pattern the manifest must declare for this link.
  String get pattern => '/files/$kind/{id}';

  /// The path the Files page opens, relative to the module.
  String get modulePath => '/$kind/$id';

  static final RegExp _id = RegExp(
    r'^stube:files:(folder|file):'
    r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );

  /// The only place a pasted link becomes a [FilesLink]. Nothing here reads the network, the
  /// clipboard or the account; it only decides whether [text] is a plain canonical Files link
  /// `<server origin>/app/files/{folder|file}/<global id>` on [serverOrigin].
  ///
  /// Returns the refusal when it is not. A refusal never carries the pasted text.
  static (FilesLink?, FilesLinkRefusal?) parse(String text, Uri serverOrigin) {
    final (segments, refusal) = _appSegments(text, serverOrigin);
    if (segments == null) return (null, refusal);
    if (segments[2] != 'files') return (null, FilesLinkRefusal.notFiles);
    if (segments.length != 5 ||
        (segments[3] != 'folder' && segments[3] != 'file')) {
      return (null, FilesLinkRefusal.notCanonical);
    }
    final id = Uri.decodeComponent(segments[4]);
    final match = _id.firstMatch(id);
    if (match == null || match.group(1) != segments[3]) {
      return (null, FilesLinkRefusal.notCanonical);
    }
    return (FilesLink._(kind: segments[3], id: id), null);
  }

  /// The path segments of [text] when it is one plain `/app/<module>…` address on [serverOrigin],
  /// else why it is not. Every segment decodes.
  static (List<String>?, FilesLinkRefusal?) _appSegments(
    String text,
    Uri serverOrigin,
  ) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) return (null, FilesLinkRefusal.empty);
    if (trimmed.length > 2048 ||
        trimmed.contains(RegExp(r'[\s\x00-\x1f\x7f]'))) {
      return (null, FilesLinkRefusal.notALink);
    }
    final Uri url;
    try {
      url = Uri.parse(trimmed);
    } on FormatException {
      return (null, FilesLinkRefusal.notALink);
    }
    if (!url.hasScheme || url.host.isEmpty) {
      return (null, FilesLinkRefusal.notALink);
    }
    if (url.scheme != 'https' && url.scheme != 'http') {
      return (null, FilesLinkRefusal.notALink);
    }
    if (url.userInfo.isNotEmpty) return (null, FilesLinkRefusal.unsafe);

    final server = canonicalOrigin(serverOrigin);
    final origin = canonicalOrigin(url);
    if (origin != server) {
      final downgraded =
          origin.host == server.host && origin.scheme != server.scheme;
      return (
        null,
        downgraded ? FilesLinkRefusal.unsafe : FilesLinkRefusal.otherServer,
      );
    }
    if (url.hasQuery || url.hasFragment) {
      return (null, FilesLinkRefusal.notCanonical);
    }

    final path = url.path.endsWith('/') && url.path.length > 1
        ? url.path.substring(0, url.path.length - 1)
        : url.path;
    final segments = path.split('/');
    if (segments.length < 3 ||
        segments[0] != '' ||
        segments[1] != 'app' ||
        !segments.skip(1).every(_plainSegment)) {
      return (null, FilesLinkRefusal.notCanonical);
    }
    return (segments, null);
  }

  /// A path segment that cannot climb out of its place: not empty, no encoded separator or dot
  /// segment.
  static bool _plainSegment(String segment) {
    if (segment.isEmpty) return false;
    final String decoded;
    try {
      decoded = Uri.decodeComponent(segment);
    } on Object {
      return false;
    }
    return !decoded.contains('/') &&
        !decoded.contains(r'\') &&
        decoded != '.' &&
        decoded != '..';
  }
}

final _musicId = RegExp(
  r'^stube:music:(track|album|artist):[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
);

/// A track in the current server's Music bundle. The bundle fetches it anew.
String? musicTrackPath(String text, Uri serverOrigin) {
  final (parts, _) = FilesLink._appSegments(text, serverOrigin);
  if (parts == null ||
      parts.length != 5 ||
      parts[2] != 'music' ||
      parts[3] != 'track') {
    return null;
  }
  final id = Uri.decodeComponent(parts.last);
  return id.startsWith('stube:music:track:') ? musicObjectPath(id) : null;
}

/// The path inside Music of a track, album or artist id, or null for anything
/// else. The bundle has no page for a playlist.
String? musicObjectPath(String id) {
  final kind = _musicId.firstMatch(id)?.group(1);
  return kind == null ? null : '/$kind/$id';
}

final RegExp _contactId = RegExp(
  r'^stube:contacts:card:'
  r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

/// The path inside Contacts of a contact id, or null for anything else.
String? contactPath(String id) =>
    _contactId.hasMatch(id) ? '/contact/$id' : null;

/// Whether [path] is one that [contactPath] makes.
bool isContactPath(String path) =>
    path.startsWith('/contact/') &&
    contactPath(path.substring('/contact/'.length)) == path;

final RegExp _eventId = RegExp(
  r'^stube:calendar:event:'
  r'([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$',
);

/// The path inside Calendar of an event id, on the day that [deepLink] names, or null for
/// anything else.
String? eventPath(String id, String deepLink) {
  final event = _eventId.firstMatch(id)?.group(1);
  if (event == null) return null;
  final day = RegExp(r'\?day=(\d{4}-\d\d-\d\d)$')
      .firstMatch(deepLink)
      ?.group(1);
  return '/event/$event${day == null ? '' : '?day=$day'}';
}

final RegExp _photosId = RegExp(
  r'^stube:photos:(album|asset|person):'
  r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

/// The path inside Photos of a canonical album, photo or person link on [serverOrigin],
/// `<server origin>/app/photos/{album|asset|person}/<global id>` or the `albums/<global id>` the web app's
/// address bar shows, or null for any other text. Checked like
/// [FilesLink.parse], without the network.
String? photosLinkPath(String text, Uri serverOrigin) {
  final (segments, _) = FilesLink._appSegments(text, serverOrigin);
  if (segments == null || segments.length != 5 || segments[2] != 'photos') {
    return null;
  }
  final id = Uri.decodeComponent(segments[4]);
  final kind = _photosId.firstMatch(id)?.group(1);
  final route = segments[3] == 'albums' ? 'album' : segments[3];
  return kind != null && kind == route ? '/$kind/$id' : null;
}

/// Whether [module] declares the module-relative [path] as a page that can be opened again. A share
/// target only makes sense with what was shared, so it is not one.
bool declaresPage(ModuleItem module, String path) {
  final surface = module.surface;
  final routes = surface?['routes'];
  if (routes is! List) return false;
  final shares = surface?['share_targets'];
  final targets = {
    if (shares is List)
      for (final share in shares)
        if (share is Map) share['route'],
  };
  final parts = '/${module.id}$path'.split('/');
  return routes.whereType<String>().any((route) {
    final pattern = route.split('/');
    return !targets.contains(route) &&
        pattern.length == parts.length &&
        pattern.indexed.every(
          (part) => part.$2 == parts[part.$1] || part.$2.startsWith('{'),
        );
  });
}

const _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';

/// The pages that one task or appointment has, and the only query each may have.
final _items = {
  'tasks': (
    page: RegExp('^/lists/stube:tasks:list:$_uuid\$'),
    query: RegExp('^task=$_uuid\$'),
  ),
  'calendar': (
    page: RegExp('^/event/$_uuid\$'),
    query: RegExp(r'^day=\d{4}-\d\d-\d\d$'),
  ),
};

/// Whether [query] says which task of the list, or which day of the appointment, [path] is about.
bool _names(String module, String path, String query) {
  final item = _items[module];
  if (item == null ||
      !item.page.hasMatch(Uri.decodeComponent(path)) ||
      !item.query.hasMatch(query)) {
    return false;
  }
  if (module != 'calendar') return true;
  final day = query.substring('day='.length);
  // A day that no month has reads as one of the next month.
  return DateTime.tryParse('${day}T00:00Z')
          ?.toIso8601String()
          .startsWith(day) ??
      false;
}

/// The page of a list in Tasks or of an appointment in Calendar that [text] names, as
/// [modulePage] reads it.
({String module, String path})? itemPage(
  String text,
  Uri serverOrigin,
  Iterable<ModuleItem> modules,
) {
  final page = modulePage(text, serverOrigin, modules);
  if (page == null) return null;
  final path = Uri.decodeComponent(page.path.split('?').first);
  return _items[page.module]?.page.hasMatch(path) ?? false ? page : null;
}

/// The app and the path inside it that [text] names, or null when it is not a plain address of a
/// page that one of the enabled [modules] declares on [serverOrigin]. A list may name one of its
/// tasks and an appointment its day; any other query is refused. Nothing here reads the network;
/// the app that shows the page decides access.
({String module, String path})? modulePage(
  String text,
  Uri serverOrigin,
  Iterable<ModuleItem> modules,
) {
  final address = text.trim();
  final mark = address.indexOf('?');
  final query = mark < 0 ? null : address.substring(mark + 1);
  final (parts, _) = FilesLink._appSegments(
    query == null ? address : address.substring(0, mark),
    serverOrigin,
  );
  if (parts == null || parts.length < 4) return null;
  final path = '/${parts.skip(3).join('/')}';
  if (query != null && !_names(parts[2], path, query)) return null;
  for (final module in modules) {
    if (module.enabled && module.id == parts[2] && declaresPage(module, path)) {
      return (module: module.id, path: query == null ? path : '$path?$query');
    }
  }
  return null;
}

/// What the server's manifest says about opening [link] in Files.
///
/// [manifest] is the body of `GET /api/v1/ui/manifest` read with the account's own token for its
/// active household. Returns null when Files can show [link], else the reason it cannot.
FilesLinkRefusal? checkFilesLink(FilesLink link, UiManifest manifest) {
  final files = manifest.modules.where((module) => module.id == 'files');
  if (files.isEmpty) return FilesLinkRefusal.filesOff;
  final module = files.first;
  if (!module.authorized) return FilesLinkRefusal.denied;
  if (module.bundle == null) return FilesLinkRefusal.filesUnsupported;
  if (!module.surface.routes.contains(link.pattern)) {
    return FilesLinkRefusal.filesUnsupported;
  }
  return null;
}

/// Whether the object the household sees for [link] is the one it names: a Files folder or
/// file whose own route is [link]'s.
bool answersLink(FilesLink link, List<ObjectRef> found) =>
    found.length == 1 &&
    found.first.id == link.id &&
    found.first.type == 'files/${link.kind}' &&
    found.first.deepLink == link.route;
