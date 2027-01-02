import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;

import 'fixture.dart';
import 'household_server.dart';

/// The Photos routes a household's library reads.
const photosAsset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';

const winterAlbumUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d8';
const newAlbumUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d7';
const albumUuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';

/// [HouseholdServer] plus what a native Photos destination reads: a Photos entry in the manifest,
/// `GET /me/session` and the library routes, each answered for the household the token is bound
/// to. Anything else goes to the wrapped server.
class NativeServer extends http.BaseClient {
  NativeServer(this.households);

  final HouseholdServer households;

  /// A small synthetic payload with the ZIP end marker the client checks.
  static final zip = [80, 75, 3, 4, 80, 75, 5, 6, ...List.filled(18, 0)];
  bool revokeDownload = false;
  int downloadItems = 1;
  Object? downloadRequest;

  /// Whether the manifest lists Photos for a household, and whether it authorizes the session.
  final photosEnabled = <String, bool>{homeId: true, cabinId: true};
  final photosAuthorized = <String, bool>{homeId: true, cabinId: true};

  /// The contract the server says it runs; Photos' package asks for `^1`.
  String contract = '1.1.0';

  /// Whether the server has ended the account's sign-in: reads answer 401 and a refresh is refused.
  bool revoked = false;

  /// What Calendar and Tasks say about today, a status to refuse one of them, and the reads.
  List<Map<String, Object?>> occurrences = [];
  List<Map<String, Object?>> dueTasks = [];
  int? occurrencesStatus;
  int? dueTasksStatus;
  Completer<void>? holdToday;
  final todayReads = <Uri>[];

  /// A status for the manifest or the session, or null to answer.
  int? manifestStatus;
  int? sessionStatus;
  final creates = <({String? key, Map<String, dynamic> body})>[];
  int? infoStatus;

  /// How the server answers a request for a video or a motion clip.
  int clipStatus = 200;
  String assetKind = 'photo';
  Completer<void>? holdInfo;
  String? sourceFile;
  String infoId = photosAsset;
  int lostCreates = 0;
  List<String> libraryIds = [photosAsset];
  String libraryMonth = '2026-07';

  /// Raised by a test that changes [libraryIds], so that the month is read again.
  var libraryVersion = 0;
  String? existingAsset;
  String? unavailableAsset;
  String? suggestion = 'stube:photos:album:$albumUuid';
  DateTime expiry = DateTime.now().toUtc().add(const Duration(minutes: 2));
  Completer<void>? holdSuggestion;
  String albumRole = 'owner';
  bool secondAlbum = false;

  /// The name of the one person found in the photos; empty finds nobody.
  String person = '';

  /// Whether the household lets Stube look for people; null for an older server.
  bool? faces;

  /// Refuses to read one person.
  int? personStatus;

  /// Reads one person without an answer.
  bool personOffline = false;

  /// Answers the next read of one person only once this completes.
  Completer<void>? holdPerson;

  Map<String, Object?> get _person => {
    'id': 'stube:photos:person:$albumUuid',
    'name': person,
    'hidden': false,
    'revision': 1,
    'cover': {
      'face': 'stube:photos:face:$albumUuid',
      'asset': photosAsset,
      'box': {'x': 0.1, 'y': 0.1, 'width': 0.2, 'height': 0.2},
    },
  };

  /// Lists enough further albums for the list to have its filter.
  bool manyAlbums = false;
  String albumDescription = '';
  String albumSort = 'taken_desc';
  String secondAlbumTitle = 'Winter';
  bool emptyAlbums = false;
  int? createStatus;
  Completer<void>? holdCreate;
  String albumTitle = 'Hillside';
  int revision = 3;
  int? renameStatus;
  int? albumStatus;
  int? deleteStatus;
  Completer<void>? holdDelete;
  int deletes = 0;
  bool albumDeleted = false;
  bool motionPhoto = false;
  bool removed = false;
  bool skipRemoval = false;
  int? removeStatus;
  Completer<void>? holdRemoval;
  final removals = <({String? key, Object? body})>[];
  String? skipAddition;
  int? addStatus;
  Completer<void>? holdAdd;
  final additions = <({String? key, Object? body})>[];
  Completer<void>? holdRename;
  final patches = <({String? match, String? key, Object? body})>[];
  bool denyAlbums = false;
  int? albumReadStatus;
  bool denyAlbumContents = false;
  Completer<void>? holdAlbums;
  String? albumFilter;
  bool searchable = true;
  List<Object>? tripHits;
  int? searchFailure;
  bool denySearch = false;
  final searches = <Uri>[];

  /// The searches without words: Home's list of recent files.
  final browses = <Uri>[];

  /// Answers the next search only once this completes.
  Completer<void>? holdSearch;

  /// What `GET /me/session` says, overriding the token's account or household when set.
  String? sessionAccount;
  String? sessionHousehold;
  String sessionRole = 'member';

  /// The household `GET /ui/manifest` names, overriding the token's when set.
  String? manifestHousehold;

  /// Answers the next manifest or session read only once this completes.
  Completer<void>? holdNextManifest;
  Completer<void>? holdNextSession;

  /// Answers every month read of the library only once this completes.
  Completer<void>? holdMonths;

  List<int>? preview;
  int originalStatus = 200;
  int thumbnailStatus = 200;
  int? previewStatus;
  bool hidden = false;

  /// Every request with the household its token was bound to.
  final requests = <({String method, String path, String? household})>[];

  /// The access tokens the library routes were read with.
  final libraryTokens = <String?>[];

  int count(String path) => requests.where((r) => r.path == path).length;

  int libraryReads() =>
      requests.where((r) => r.path.startsWith('/api/photos/')).length;

  Map<String, Object?> _photosModule(String household) => {
    'id': 'photos',
    'version': '0.1.0',
    'authorized': photosAuthorized[household] ?? true,
    'surface': {
      'nav': {'name': 'Photos', 'icon': 'photos'},
      'routes': ['/photos', '/photos/asset/{id}', '/photos/album/{id}'],
      'open_with': <Object>[],
      'share_targets': <Object>[],
    },
    'bundle': null,
    'content_reads': <String>[],
  };

  /// The shared albums with news, and what the first one holds; null leaves the fake's own.
  List<Map<String, Object?>>? newShared;
  List<Map<String, Object?>>? newItems;

  /// How many of [newItems] a page holds, what cursor a page gives instead of its own, and the
  /// pictures whose thumbnail cannot be read.
  int newPageSize = 100;
  String? Function(int read)? newCursor;
  Set<String> unreadable = const {};
  int newReads = 0;

  /// Answers the next read of [newItems] only once this completes.
  Completer<void>? holdNewItems;

  /// How many shared albums the count of new albums finds.
  int newAlbums = 0;

  /// Whether that count cannot be read.
  bool countFails = false;

  /// Answers the next read of that count only once this completes.
  Completer<void>? holdCount;

  /// How often it was read.
  int countReads = 0;

  /// Whether discovery says the server has a notification list.
  bool notifications = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final bearer = request.headers['authorization']?.split(' ').last ?? '';
    final household = _claim(bearer);
    final path = request.url.path;
    // The read that counts albums with something new: the only one that asks
    // for 100 to a page. It stays out of [requests] and [albumFilter], which
    // follow what the person opened.
    if (path == '/api/photos/v1/albums' &&
        request.method == 'GET' &&
        request.url.queryParameters['limit'] == '100') {
      if (request.url.queryParameters['filter'] != 'shared') {
        return _json({'items': <Object>[]}, request);
      }
      countReads++;
      if (countFails) return _problem(503, request);
      final answer = newShared;
      final held = holdCount;
      holdCount = null;
      if (held != null) await held.future;
      if (answer case final albums?) {
        return _json({'items': albums}, request);
      }
      return _json({
        'items': [
          for (var i = 0; i < newAlbums; i++)
            {
              'id': 'stube:photos:album:0190a000-0000-7000-8000-00000000000$i',
              'owner': 'stube:identity:account:alex',
              'role': 'viewer',
              'title': 'New $i',
              'description': '',
              'count': 1,
              'shared': true,
              'never_opened': true,
              'updated_at': '2026-01-01T00:00:00Z',
            },
        ],
      }, request);
    }
    requests.add((method: request.method, path: path, household: household));
    if (newItems != null &&
        path.startsWith('/api/photos/v1/assets/') &&
        path.endsWith('/thumbnail/thumb')) {
      if (unreadable.contains(path.split('/')[5])) {
        return _problem(404, request);
      }
      return http.StreamedResponse(
        Stream.value(preview!),
        200,
        request: request,
        headers: {'content-type': 'image/png'},
      );
    }
    if (newItems case final items?
        when path == '/api/photos/v1/albums/$albumUuid/assets') {
      final held = holdNewItems;
      holdNewItems = null;
      if (held != null) await held.future;
      final from = int.tryParse(request.url.queryParameters['cursor'] ?? '');
      final start = from ?? 0;
      final end = start + newPageSize;
      final next = newCursor != null
          ? newCursor!(newReads)
          : end < items.length
          ? '$end'
          : null;
      newReads++;
      return _json({
        'items': items.skip(start).take(newPageSize).toList(),
        'next_cursor': ?next,
      }, request);
    }
    const downloads = '/api/photos/v1/downloads';
    final address = '$downloads/${'a' * 43}';
    if (path == downloads && request.method == 'POST') {
      downloadRequest = jsonDecode(await request.finalize().bytesToString());
      return _reply(
        201,
        jsonEncode({
          'download': address,
          'items': downloadItems,
          'bytes': zip.length,
          'name': 'Hillside.zip',
        }),
        'application/json',
        request,
      );
    }
    if (path == address && request.method == 'GET') {
      if (revokeDownload) return _problem(404, request);
      return http.StreamedResponse(
        Stream.value(zip),
        200,
        headers: {'content-type': 'application/zip'},
        request: request,
      );
    }
    if (path == '/oauth/token' && revoked) {
      return _reply(
        400,
        jsonEncode({'error': 'invalid_grant'}),
        'application/json',
        request,
      );
    }
    switch (path) {
      case '/.well-known/stube':
        return _json({
          'name': 'Home',
          'version': '0.1.0',
          'modules': <Object>[],
          'links': {
            'openid-configuration':
                '${request.url.origin}/.well-known/openid-configuration',
          },
          if (notifications) 'notifications': {'href': '/api/v1/notifications'},
          if (searchable)
            'search': {
              'source_types': ['photos/asset'],
            },
        }, request);
      case '/api/photos/v1/persons':
        return _json({
          'items': [if (person.isNotEmpty) _person],
          'next_cursor': null,
        }, request);
      case '/api/photos/v1/status':
        return _json({
          'intelligence': {
            'semantic': {'enabled': false, 'reading': false},
            'worker': {'state': 'ready'},
            if (faces case final enabled?)
              'faces': {'enabled': enabled, 'data': 'none'},
          },
        }, request);
      case '/api/v1/settings/photos/household':
        final body =
            jsonDecode((request as http.Request).body) as Map<String, dynamic>;
        faces = body['face_recognition'] as bool;
        return _json({
          'household': body,
          'account': <String, Object>{},
        }, request);
      case '/api/photos/v1/persons/$albumUuid':
        await holdPerson?.future;
        if (personOffline) throw http.ClientException('offline');
        final status = personStatus ?? (person.isEmpty ? 404 : null);
        return status == null
            ? _json(_person, request)
            : _problem(status, request);
      case '/api/photos/v1/album-handoff':
        await holdSuggestion?.future;
        if (suggestion == null) return _problem(404, request);
        return _json({
          'album': suggestion,
          'expires_at': expiry.toIso8601String(),
        }, request);
      case '/api/photos/v1/albums':
        if (request.method == 'POST') {
          final body = jsonDecode(
            utf8.decode(await request.finalize().toBytes()),
          ) as Map<String, dynamic>;
          creates.add((key: request.headers['idempotency-key'], body: body));
          await holdCreate?.future;
          if (createStatus != null) return _problem(createStatus!, request);
          if (lostCreates > 0) {
            lostCreates--;
            throw http.ClientException('Lost reply');
          }
          return _json({
            'id': 'stube:photos:album:$newAlbumUuid',
            'role': 'owner',
            'title': body['title'],
            'revision': 1,
            'description': body['description'] ?? '',
            'sort': 'taken_desc',
            'created_at': '2026-01-01T00:00:00Z',
            'updated_at': '2026-01-01T00:00:00Z',
          }, request);
        }
        albumFilter = request.url.queryParameters['filter'];
        await holdAlbums?.future;
        if (emptyAlbums && creates.isEmpty) {
          return _json({'items': <Object>[]}, request);
        }
        if (denyAlbums) return _problem(403, request);
        return _json({
          'items': [
            if (secondAlbum)
              {
                'id': 'stube:photos:album:$winterAlbumUuid',
                'role': 'owner',
                'title': secondAlbumTitle,
                'description': '',
                'count': 0,
                'shared': false,
                'updated_at': '2026-01-01T00:00:00Z',
              },
            if (!albumDeleted)
              {
                'id':
                    'stube:photos:album:${emptyAlbums ? newAlbumUuid : albumUuid}',
                'role': 'owner',
                'title': emptyAlbums ? creates.last.body['title'] : albumTitle,
                'description': emptyAlbums
                    ? creates.last.body['description'] ?? ''
                    : albumDescription,
                'count': removed ? 0 : 1,
                'shared': false,
                'updated_at': '2026-01-01T00:00:00Z',
              },
            for (var i = 10; i < 20 && manyAlbums; i++)
              {
                'id': 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3f0$i',
                'role': 'owner',
                'title': 'Zoo $i',
                'description': '',
                'count': 0,
                'shared': false,
                'updated_at': '2026-01-01T00:00:00Z',
              },
          ],
        }, request);
      case '/api/photos/v1/albums/$albumUuid':
        if (request.method == 'GET' && albumReadStatus != null) {
          return _problem(albumReadStatus!, request);
        }
        if (request.method == 'DELETE') {
          deletes++;
          await holdDelete?.future;
          if (deleteStatus != null) return _problem(deleteStatus!, request);
          albumDeleted = true;
          return http.StreamedResponse(
            const Stream.empty(),
            204,
            request: request,
          );
        }
        if (request.method == 'PATCH') {
          final body = jsonDecode(
            utf8.decode(await request.finalize().toBytes()),
          ) as Map<String, dynamic>;
          patches.add((
            match: request.headers['if-match'],
            key: request.headers['idempotency-key'],
            body: body,
          ));
          await holdRename?.future;
          if (renameStatus != null) return _problem(renameStatus!, request);
          if (request.headers['if-match'] != '"$revision"') {
            return _problem(412, request);
          }
          albumSort = body['sort'] as String? ?? albumSort;
          albumTitle = body['title'] as String? ?? albumTitle;
          albumDescription = body['description'] as String? ?? albumDescription;
          revision++;
        }
        if (albumStatus != null) return _problem(albumStatus!, request);
        return _json({
          'id': 'stube:photos:album:$albumUuid',
          'role': albumRole,
          'title': albumTitle,
          'revision': revision,
          'description': albumDescription,
          'sort': albumSort,
          'created_at': '2026-01-01T00:00:00Z',
          'updated_at': '2026-01-01T00:00:00Z',
        }, request);
      case '/api/photos/v1/albums/$albumUuid/assets/remove':
        if (request.method != 'POST') throw StateError('Expected POST');
        removals.add((
          key: request.headers['idempotency-key'],
          body: jsonDecode(utf8.decode(await request.finalize().toBytes())),
        ));
        await holdRemoval?.future;
        if (removeStatus != null) return _problem(removeStatus!, request);
        removed = true;
        return _json({
          'removed': [if (!skipRemoval) photosAsset],
          'skipped': [
            if (skipRemoval) {'id': photosAsset, 'reason': 'not-found'},
          ],
        }, request);
      case '/api/photos/v1/albums/$winterAlbumUuid/assets':
      case '/api/photos/v1/albums/$newAlbumUuid/assets':
      case '/api/photos/v1/albums/$albumUuid/assets':
        if (request.method == 'POST') {
          additions.add((
            key: request.headers['idempotency-key'],
            body: jsonDecode(utf8.decode(await request.finalize().toBytes())),
          ));
          await holdAdd?.future;
          if (addStatus != null) return _problem(addStatus!, request);
          final ids = (additions.last.body as Map)['assets'] as List;
          return _json({
            'added': [
              if (skipAddition == null)
                for (final id in ids)
                  if (id != unavailableAsset && id != existingAsset) id,
            ],
            'skipped': [
              if (existingAsset != null)
                {'id': existingAsset, 'reason': 'already-present'},
              if (unavailableAsset != null)
                {'id': unavailableAsset, 'reason': 'not-found'},
              if (skipAddition != null)
                {'id': photosAsset, 'reason': skipAddition},
            ],
          }, request);
        }
        if (denyAlbumContents) return _problem(403, request);
        if (removed) return _json({'items': <Object>[]}, request);
        return _json({
          'items': [
            {
              'id': photosAsset,
              'archived': false,
              'favourite': false,
              'has_motion': motionPhoto,
              'kind': assetKind,
              'taken_local': '2026-01-01T00:00:00',
              'thumb_v': 'v1',
            },
          ],
        }, request);
      case '/api/calendar/v1/occurrences':
      case '/api/tasks/v1/chores/due':
        todayReads.add(request.url);
        final events = path.contains('calendar');
        final items = events ? occurrences : dueTasks;
        final status = events ? occurrencesStatus : dueTasksStatus;
        if (holdToday case final held?) await held.future;
        if (status != null) return _problem(status, request);
        return _json({
          'items': items,
          'next_cursor': null,
          if (events) 'incomplete': false,
        }, request);
      case '/api/v1/search':
        (request.url.queryParameters.containsKey('query') ? searches : browses)
            .add(request.url);
        // What this request answers is fixed when it arrives, however long it is held.
        final answer = tripHits;
        final held = holdSearch;
        holdSearch = null;
        if (held != null) await held.future;
        if (denySearch) return _problem(403, request);
        if (searchFailure case final status?) return _problem(status, request);
        if (answer case final hits?) {
          return _json({
            'facets': <Object>[],
            'facets_exact': true,
            'items': hits,
          }, request);
        }
        return _json({
          'facets': <Object>[],
          'facets_exact': true,
          'items': [
            {
              'id': photosAsset,
              'title': 'Garden',
              'type': 'photos/asset',
              'mime': assetKind == 'video' ? 'video/mp4' : 'image/jpeg',
              'deep_link': '/photos',
              'icon': 'photo',
              'score': 1.0,
              'snippet': '',
              'updated_at': '2026-01-01T00:00:00Z',
            },
          ],
        }, request);
      case '/api/v1/ui/manifest':
        final gate = holdNextManifest;
        holdNextManifest = null;
        if (gate != null) await gate.future;
        final status = revoked ? 401 : manifestStatus;
        if (status != null) return _problem(status, request);
        final manifest = Map<String, Object?>.of(
          households.manifestFor(household),
        );
        manifest['contract'] = contract;
        manifest['household'] = {
          'id': manifestHousehold ?? household,
          'name': 'Home',
        };
        if (photosEnabled[household] ?? false) {
          manifest['modules'] = [
            ...manifest['modules']! as List<Object?>,
            _photosModule(household!),
          ];
        }
        return _json(manifest, request);
      case '/api/v1/me/session':
        final gate = holdNextSession;
        holdNextSession = null;
        if (gate != null) await gate.future;
        final status = revoked ? 401 : sessionStatus;
        if (status != null) return _problem(status, request);
        final parts = bearer.split('.');
        String? account;
        if (parts.length == 3) {
          try {
            final payload = jsonDecode(
              utf8.decode(base64Url.decode(base64Url.normalize(parts[1]))),
            ) as Map<String, dynamic>;
            account = payload['sub'] as String?;
          } on Object {
            account = null;
          }
        }
        return _json({
          'account_id': sessionAccount ?? account ?? subject,
          'household_id': sessionHousehold ?? household,
          'role': sessionRole,
          'client_id': 'stube-app',
          'scopes': ['core:read', 'photos:read'],
          'kind': 'user',
        }, request);
      case '/api/photos/v1/timeline/buckets':
        libraryTokens.add(bearer);
        return _json({
          'buckets': [
            {
              'count': libraryIds.length,
              'etag': 'july-$household-$libraryVersion',
              'key': libraryMonth,
            },
          ],
        }, request);
    }
    if (path.startsWith('/api/photos/v1/timeline/buckets/')) {
      libraryTokens.add(bearer);
      final gate = holdMonths;
      if (gate != null) await gate.future;
      return _json({
        'items': [
          for (final id in libraryIds)
            {
              'archived': false,
              'favourite': false,
              'has_motion': motionPhoto,
              'id': id,
              'kind': assetKind,
              'taken_local': '$libraryMonth-05T10:00:00',
              'thumb_v': 'v1',
            },
        ],
      }, request);
    }
    final photo = preview;
    final asset = '/api/photos/v1/assets/${photosAsset.split(':').last}';
    if (path == asset) {
      await holdInfo?.future;
      if (infoStatus != null) return _problem(infoStatus!, request);
      return _json({
        'id': infoId,
        if (sourceFile != null) 'source': {'file': sourceFile},
        'kind': assetKind,
        'file_name': 'Harbour.jpg',
        'width': 2048,
        'height': 1536,
        'size': 12345,
        'revision': 1,
        'media_type': 'image/jpeg',
        'state': 'ready',
        'has_motion': motionPhoto,
        'taken_local': '2026-07-05 9:17:00.0',
        'taken_at': '2026-07-05T07:17:00Z',
        'camera': {'make': 'Example', 'model': 'Lens 2'},
        'place': {'city': 'Kiel', 'country': 'Germany'},
        'file_path': 'private/path',
        'sources': {'taken': 'exif'},
        'account_state': {
          'favourite': false,
          'hidden': hidden,
          'archived': false,
        },
      }, request);
    }
    if (path == '$asset/motion' ||
        (path == '$asset/original' && assetKind == 'video')) {
      if (clipStatus != 200) return _problem(clipStatus, request);
      return http.StreamedResponse(
        Stream.value([0]),
        200,
        request: request,
        headers: {'content-type': 'video/mp4'},
      );
    }
    if (photo != null &&
        (path.endsWith('/thumbnail/thumb') ||
            path == '$asset/thumbnail/preview' ||
            path == '$asset/original')) {
      if (path == '$asset/thumbnail/preview' && previewStatus != null) {
        return _problem(previewStatus!, request);
      }
      if (path == '$asset/original' && originalStatus != 200) {
        return _problem(originalStatus, request);
      }
      if (path.endsWith('/thumbnail/thumb') && thumbnailStatus != 200) {
        return _problem(thumbnailStatus, request);
      }
      return http.StreamedResponse(
        Stream.value(photo),
        200,
        request: request,
        headers: {'content-type': 'image/png'},
      );
    }
    return households.client.send(request);
  }

  static String? _claim(String token) {
    final parts = token.split('.');
    if (parts.length != 3) return null;
    final payload = jsonDecode(
      utf8.decode(base64Url.decode(base64Url.normalize(parts[1]))),
    ) as Map<String, dynamic>;
    return payload['hh'] as String?;
  }

  static http.StreamedResponse _json(Object body, http.BaseRequest request) =>
      _reply(200, jsonEncode(body), 'application/json', request);

  static http.StreamedResponse _problem(int status, http.BaseRequest request) =>
      _reply(
        status,
        jsonEncode({
          'type': status == 403
              ? 'urn:stube:problem:forbidden'
              : status == 401
              ? 'urn:stube:problem:unauthenticated'
              : 'urn:stube:problem:unavailable',
          'title': 'problem',
          'status': status,
        }),
        'application/problem+json',
        request,
      );

  static http.StreamedResponse _reply(
    int status,
    String body,
    String type,
    http.BaseRequest request,
  ) => http.StreamedResponse(
    Stream.value(utf8.encode(body)),
    status,
    headers: {'content-type': type, if (status == 429) 'retry-after': '30'},
    request: request,
  );
}
