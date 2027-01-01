// In-memory Tables API for tables_hub_test.dart. Uses the real generated client
// contract: bearer auth, local UUID paths, If-Match revisions, Idempotency-Key
// mutations, row query parameters, export and the one-shot 503 refresh case.
import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;

import 'support/fixture.dart';
import 'support/household_server.dart';
import 'support/native_server.dart';

typedef TableCall = ({
  String method,
  String path,
  String account,
  String? key,
  String? match,
});

class TablesServer extends NativeServer {
  TablesServer(super.households) {
    photosEnabled[homeId] = false;
  }

  static const memberAccount =
      'stube:core:account:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';

  final _tables = <String, Map<String, dynamic>>{};
  final _rows = <String, Map<String, Map<String, dynamic>>>{};
  final _grants = <String, Map<String, String>>{};
  var _next = 1;

  final calls = <TableCall>[];
  final unauthorized = <String>[];
  final tableReads = <({String id, String account})>[];
  final queries = <Uri>[];
  final exportReads = <String>[];
  final memberWrites = <({String account, Map<String, dynamic> body})>[];

  /// Arms one 503 for the first membership GET after the next successful grant.
  bool failMemberReadAfterGrant = false;
  int failedMemberReads = 0;
  var _failNextMemberRead = false;

  /// Answers every member read with this status.
  int? memberReadStatus;

  /// Answers every grant or removal with this status and changes nothing.
  int? memberWriteStatus;

  /// The next export emits a prefix, then fails; the retry succeeds.
  bool failExportAfterBytes = false;

  /// The next export emits a prefix and stays open until its listener cancels.
  bool holdExport = false;

  /// The next export stays open with no chunks until its listener cancels.
  bool holdExportBeforeFirstChunk = false;
  bool exportListened = false;
  bool exportCancelled = false;

  /// Holds the next row patch after it was accepted and before it is applied.
  Completer<void>? holdRowPatch;

  /// Holds the next schema patch reply after the change was stored.
  Completer<void>? holdTablePatch;

  /// How many create-table replies are lost after the table was stored.
  int lostCreateReplies = 0;

  /// How many add-row replies are lost after the row was stored.
  int lostAddRowReplies = 0;

  final _replays =
      <String, ({String body, Map<String, dynamic> response, int? etag})>{};

  /// Holds the next row-list response after its snapshot was taken.
  Completer<void>? holdRowList;

  /// Fails row-list GETs with this HTTP status until cleared.
  int? rowListStatus;

  /// Refuses every Tables request with this HTTP status until cleared.
  int? tablesStatus;

  /// Rows per page of a row list; null sends them all.
  int? rowPageSize;

  /// Holds the next table-detail response after its snapshot was taken.
  Completer<void>? holdTableRead;

  /// Holds the next table-list response until released.
  Completer<void>? holdTableList;

  /// Fails the next table-list GET with this HTTP status (a problem body).
  int? failNextTableListStatus;

  /// Throws a transport failure on the next table-list GET.
  bool failNextTableListTransport = false;

  /// How many table-list GETs answered (after any hold and failure).
  int tableListReplies = 0;

  /// Holds the next row-detail response after its snapshot was taken.
  Completer<void>? holdRowGet;

  /// Fails the next table-detail GET with this HTTP status (a problem body).
  int? failNextTableReadStatus;

  /// Throws a transport failure on the next table-detail GET.
  bool failNextTableReadTransport = false;

  /// How many table-detail GETs failed through the two knobs above.
  int failedTableReads = 0;

  /// Holds the next export response before its stream is returned.
  Completer<void>? holdExportResponse;

  /// Lets the next held export response ignore cancellation and still release its headers.
  bool ignoreExportAbort = false;

  /// Whether a held export response was aborted before its headers were released.
  bool exportAborted = false;

  /// How many row patches the server applied.
  int rowPatches = 0;

  /// How many rows the server deleted.
  int rowDeletes = 0;

  String _id() =>
      '018f0f3e-8b2a-7c11-9a4d-6d10a2b3${(_next++).toRadixString(16).padLeft(4, '0')}';

  int revisionOf(String id) => _tables[id]!['revision'] as int;

  String? grantOf(String id, String account) => _grants[id]?[account];

  /// Simulates the owner revoking [account] from another client.
  void revokeOnServer(String id, String account) {
    _grants[id]?.remove(account);
    _tables[id]!['revision'] = revisionOf(id) + 1;
  }

  /// Simulates the owner changing [account]'s role from another client.
  void setGrantOnServer(String id, String account, String role) {
    _grants[id]![account] = role;
    _tables[id]!['revision'] = revisionOf(id) + 1;
  }

  void clearLog() {
    calls.clear();
    unauthorized.clear();
    tableReads.clear();
    queries.clear();
    exportReads.clear();
    memberWrites.clear();
    failedMemberReads = 0;
    failMemberReadAfterGrant = false;
    _failNextMemberRead = false;
    memberReadStatus = null;
    memberWriteStatus = null;
    holdExport = false;
    holdExportBeforeFirstChunk = false;
    exportListened = false;
    exportCancelled = false;
    holdRowList = null;
    rowListStatus = null;
    tablesStatus = null;
    rowPageSize = null;
    holdRowPatch = null;
    holdTablePatch = null;
    holdTableRead = null;
    holdTableList = null;
    failNextTableListStatus = null;
    failNextTableListTransport = false;
    tableListReplies = 0;
    holdRowGet = null;
    failNextTableReadStatus = null;
    failNextTableReadTransport = false;
    failedTableReads = 0;
    holdExportResponse = null;
    ignoreExportAbort = false;
    exportAborted = false;
    lostCreateReplies = 0;
    lostAddRowReplies = 0;
  }

  String? _accountOf(http.BaseRequest request) {
    final header = request.headers['authorization'];
    for (final account in [subject, memberAccount]) {
      // A token minted by signing in again says so.
      for (final fresh in [false, true]) {
        final token = accessFor(homeId, account: account, fresh: fresh);
        if (header == 'Bearer $token') return account;
      }
    }
    return null;
  }

  String? _role(String id, String account) => _tables[id] == null
      ? null
      : account == subject
      ? 'owner'
      : _grants[id]?[account];

  Map<String, dynamic> _table(String id, String account) => {
    'id': id,
    'title': _tables[id]!['title'],
    'revision': _tables[id]!['revision'],
    'role': _role(id, account),
    'fields': _tables[id]!['fields'],
  };

  int? _revision(http.BaseRequest request) => int.tryParse(
    (request.headers['if-match'] ?? '').replaceAll(
      RegExp(r'^"|"$|-(gzip|br|zstd)$'),
      '',
    ),
  );

  http.StreamedResponse _json(
    int status,
    Object body, {
    int? etag,
    String type = 'application/json',
  }) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    status,
    headers: {'content-type': type, if (etag != null) 'etag': '"$etag"'},
  );

  http.StreamedResponse _ok(Object body, {int? etag}) =>
      _json(200, body, etag: etag);

  http.StreamedResponse _problem(int status, String type) => _json(status, {
    'type': 'urn:stube:problem:$type',
    'title': type,
    'status': status,
  }, type: 'application/problem+json');

  Future<Map<String, dynamic>> _body(http.BaseRequest request) async {
    final text = await request.finalize().bytesToString();
    return text.isEmpty
        ? <String, dynamic>{}
        : jsonDecode(text) as Map<String, dynamic>;
  }

  Map<String, dynamic> _copy(Object? value) =>
      jsonDecode(jsonEncode(value)) as Map<String, dynamic>;

  http.StreamedResponse? _replay(
    http.BaseRequest request,
    String account,
    String key,
    Map<String, dynamic> body,
  ) {
    final id = '${request.method} ${request.url.path} $account $key';
    final seen = _replays[id];
    if (seen == null) return null;
    if (seen.body != jsonEncode(body)) {
      return _problem(422, 'idempotency-key-reused');
    }
    return _ok(seen.response, etag: seen.etag);
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final path = request.url.path;
    final account = _accountOf(request);
    // A refused read refreshes the token first, which works until the sign-in has ended.
    if (path == '/oauth/token' &&
        (tablesStatus == 401 ||
            rowListStatus == 401 ||
            memberReadStatus == 401) &&
        !revoked &&
        request is http.Request &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      return _json(200, {
        'access_token': accessFor(homeId),
        'refresh_token': 'refresh-again',
        'expires_in': 3600,
      });
    }
    if (path == '/api/v1/me/session' && account != null) {
      return _json(200, {
        'account_id': account,
        'household_id': homeId,
        'role': account == subject ? 'owner' : 'member',
        'client_id': 'stube-app',
        'scopes': ['core:read', 'tables:read', 'tables:write'],
        'kind': 'user',
      });
    }
    if (!path.startsWith('/api/tables/v1/tables')) {
      return super.send(request);
    }
    if (account == null) {
      unauthorized.add('${request.method} $path');
      return _problem(401, 'unauthenticated');
    }
    final key = request.headers['idempotency-key'];
    calls.add((
      method: request.method,
      path: path,
      account: account,
      key: key,
      match: request.headers['if-match'],
    ));
    if (request.method != 'GET' && key == null) {
      return _problem(400, 'validation');
    }

    if (tablesStatus case final status?) {
      return _problem(status, status == 401 ? 'unauthenticated' : 'forbidden');
    }

    final tail = request.url.pathSegments.skip(4).toList();
    if (tail.isEmpty) {
      if (request.method == 'GET') {
        final snapshot = {
          'items': [
            for (final id in _tables.keys)
              if (_role(id, account) != null) _table(id, account),
          ],
        };
        final responseHold = holdTableList;
        if (responseHold != null) {
          holdTableList = null;
          await responseHold.future;
        }
        tableListReplies++;
        final failureStatus = failNextTableListStatus;
        if (failureStatus != null) {
          failNextTableListStatus = null;
          return _problem(
            failureStatus,
            failureStatus == 503 ? 'unavailable' : 'failed',
          );
        }
        if (failNextTableListTransport) {
          failNextTableListTransport = false;
          throw http.ClientException('connection lost');
        }
        return _ok(snapshot);
      }
      final body = await _body(request);
      final replay = _replay(request, account, key!, body);
      if (replay != null) {
        if (lostCreateReplies > 0) {
          lostCreateReplies--;
          throw http.ClientException('Lost reply');
        }
        return replay;
      }
      final id = _id();
      _tables[id] = <String, dynamic>{
        'title': body['title'],
        'revision': 1,
        'fields': <Object>[],
      };
      _rows[id] = {};
      _grants[id] = {};
      final response = _copy(_table(id, account));
      _replays['${request.method} ${request.url.path} $account $key'] = (
        body: jsonEncode(body),
        response: response,
        etag: 1,
      );
      if (lostCreateReplies > 0) {
        lostCreateReplies--;
        throw http.ClientException('Lost reply');
      }
      return _ok(response, etag: 1);
    }

    final id = tail[0];
    final role = _role(id, account);
    if (role == null) return _problem(404, 'not-found');
    if (tail.length == 1) {
      if (request.method == 'PATCH') {
        if (role != 'owner') return _problem(403, 'forbidden');
        if (_revision(request) != revisionOf(id)) {
          return _problem(412, 'precondition-failed');
        }
        final body = await _body(request);
        _tables[id]!['title'] = body['title'];
        _tables[id]!['revision'] = revisionOf(id) + 1;
        final patchHold = holdTablePatch;
        if (patchHold != null) {
          holdTablePatch = null;
          await patchHold.future;
        }
        return _ok(_table(id, account), etag: revisionOf(id));
      }
      if (request.method != 'GET') return _problem(404, 'not-found');
      tableReads.add((id: id, account: account));
      final failureStatus = failNextTableReadStatus;
      if (failureStatus != null) {
        failNextTableReadStatus = null;
        failedTableReads++;
        return _problem(
          failureStatus,
          failureStatus == 503
              ? 'unavailable'
              : failureStatus == 403
              ? 'forbidden'
              : failureStatus == 404
              ? 'not-found'
              : 'failed',
        );
      }
      if (failNextTableReadTransport) {
        failNextTableReadTransport = false;
        failedTableReads++;
        throw http.ClientException('connection lost');
      }
      final snapshot =
          jsonDecode(jsonEncode(_table(id, account))) as Map<String, dynamic>;
      final responseHold = holdTableRead;
      if (responseHold != null) {
        holdTableRead = null;
        await responseHold.future;
      }
      return _ok(snapshot, etag: snapshot['revision'] as int);
    }

    if (tail[1] == 'fields') {
      if (role != 'owner') return _problem(403, 'forbidden');
      if (_revision(request) != revisionOf(id)) {
        return _problem(412, 'precondition-failed');
      }
      final body = await _body(request);
      final fields = (_tables[id]!['fields'] as List)
          .cast<Map<String, dynamic>>();
      if (tail.length == 3 && request.method == 'PATCH') {
        final field = fields.where((f) => f['id'] == tail[2]).firstOrNull;
        if (field == null) return _problem(404, 'not-found');
        field['name'] = body['name'];
      } else if (tail.length == 2 && request.method == 'POST') {
        fields.add(<String, dynamic>{
          'id': _id(),
          'name': body['name'],
          'kind': body['kind'],
        });
      } else {
        return _problem(404, 'not-found');
      }
      _tables[id]!['revision'] = revisionOf(id) + 1;
      return _ok(_table(id, account), etag: revisionOf(id));
    }

    if (tail[1] == 'members') {
      if (role != 'owner') return _problem(403, 'forbidden');
      if (tail.length == 2 && request.method == 'GET') {
        if (memberReadStatus case final status?) {
          return _problem(
            status,
            status == 401 ? 'unauthenticated' : 'unavailable',
          );
        }
        if (_failNextMemberRead) {
          _failNextMemberRead = false;
          failedMemberReads++;
          return _problem(503, 'unavailable');
        }
        final accounts = _grants[id]!.keys.toList()..sort();
        return _ok({
          'items': [
            for (final accountId in accounts)
              {'account_id': accountId, 'role': _grants[id]![accountId]},
          ],
        });
      }
      if (memberWriteStatus case final status?
          when tail.length == 3 && request.method != 'GET') {
        return _problem(status, 'unavailable');
      }
      if (tail.length == 3 && request.method == 'DELETE') {
        if (_revision(request) != revisionOf(id)) {
          return _problem(412, 'precondition-failed');
        }
        _grants[id]!.remove(tail[2]);
        _tables[id]!['revision'] = revisionOf(id) + 1;
        return _ok(_table(id, account), etag: revisionOf(id));
      }
      if (tail.length == 3 && request.method == 'PUT') {
        if (_revision(request) != revisionOf(id)) {
          return _problem(412, 'precondition-failed');
        }
        final body = await _body(request);
        final target = tail[2];
        _grants[id]![target] = body['role'] as String;
        memberWrites.add((account: target, body: body));
        if (failMemberReadAfterGrant) {
          failMemberReadAfterGrant = false;
          _failNextMemberRead = true;
        }
        _tables[id]!['revision'] = revisionOf(id) + 1;
        return _ok(_table(id, account), etag: revisionOf(id));
      }
      return _problem(404, 'not-found');
    }

    if (tail[1] == 'rows') {
      if (tail.length == 2 && request.method == 'GET') {
        queries.add(request.url);
        var rows = _rows[id]!.values.toList();
        final q = request.url.queryParameters;
        final filterField = q['filter_field'];
        final filterValue = q['filter_value'];
        if (filterField != null && filterValue != null) {
          rows = rows.where((row) {
            final cell = (row['cells'] as Map)[filterField] as Map?;
            return '${cell?['value']}' == filterValue;
          }).toList();
        }
        final from = int.parse(q['cursor'] ?? '0');
        final to = from + (rowPageSize ?? rows.length);
        final page = {
          'items': [
            for (final row in rows.skip(from).take(to - from))
              jsonDecode(jsonEncode(row)) as Map<String, dynamic>,
          ],
          'next_cursor': to < rows.length ? '$to' : null,
        };
        if (rowListStatus case final status?) {
          return _problem(status, 'unavailable');
        }
        final responseHold = holdRowList;
        if (responseHold != null) {
          holdRowList = null;
          await responseHold.future;
        }
        return _ok(page);
      }
      if (tail.length == 2 && request.method == 'POST') {
        if (role != 'owner' && role != 'editor') {
          return _problem(403, 'forbidden');
        }
        final body = await _body(request);
        final replay = _replay(request, account, key!, body);
        if (replay != null) {
          if (lostAddRowReplies > 0) {
            lostAddRowReplies--;
            throw http.ClientException('Lost reply');
          }
          return replay;
        }
        final rowId = _id();
        final row = <String, dynamic>{
          'id': rowId,
          'revision': 1,
          'cells': body['cells'],
        };
        _rows[id]![rowId] = row;
        final response = _copy(row);
        _replays['${request.method} ${request.url.path} $account $key'] = (
          body: jsonEncode(body),
          response: response,
          etag: 1,
        );
        if (lostAddRowReplies > 0) {
          lostAddRowReplies--;
          throw http.ClientException('Lost reply');
        }
        return _ok(response, etag: 1);
      }
      if (tail.length == 3) {
        final row = _rows[id]![tail[2]];
        if (row == null) return _problem(404, 'not-found');
        if (request.method == 'GET') {
          final snapshot = jsonDecode(jsonEncode(row)) as Map<String, dynamic>;
          final responseHold = holdRowGet;
          if (responseHold != null) {
            holdRowGet = null;
            await responseHold.future;
          }
          return _ok(snapshot, etag: snapshot['revision'] as int);
        }
        if (role != 'owner' && role != 'editor') {
          return _problem(403, 'forbidden');
        }
        if (_revision(request) != row['revision']) {
          return _problem(412, 'precondition-failed');
        }
        if (request.method == 'DELETE') {
          _rows[id]!.remove(tail[2]);
          rowDeletes++;
          return _ok({'id': tail[2], 'revision': (row['revision'] as int) + 1});
        }
        if (request.method != 'PATCH') return _problem(404, 'not-found');
        final body = await _body(request);
        final held = holdRowPatch;
        holdRowPatch = null;
        if (held != null) await held.future;
        final merged = Map<String, dynamic>.from(row['cells'] as Map);
        for (final entry in (body['cells'] as Map<String, dynamic>).entries) {
          if (entry.value == null) {
            merged.remove(entry.key);
          } else {
            merged[entry.key] = entry.value;
          }
        }
        row['cells'] = merged;
        row['revision'] = (row['revision'] as int) + 1;
        rowPatches++;
        return _ok(row, etag: row['revision'] as int);
      }
      return _problem(404, 'not-found');
    }

    if (tail.length == 2 && tail[1] == 'export' && request.method == 'GET') {
      exportReads.add(id);
      final responseHold = holdExportResponse;
      if (responseHold != null) {
        holdExportResponse = null;
        final ignoreAbort = ignoreExportAbort;
        ignoreExportAbort = false;
        final abort = request is http.Abortable ? request.abortTrigger : null;
        if (abort != null && !ignoreAbort) {
          final first = await Future.any<String>([
            responseHold.future.then((_) => 'answer'),
            abort.then((_) => 'aborted'),
          ]);
          if (first == 'aborted') {
            exportAborted = true;
            throw http.RequestAbortedException(request.url);
          }
        } else {
          await responseHold.future;
        }
      }
      final hold = holdExport;
      holdExport = false;
      final holdBeforeFirstChunk = holdExportBeforeFirstChunk;
      holdExportBeforeFirstChunk = false;
      final fail = failExportAfterBytes;
      failExportAfterBytes = false;
      return http.StreamedResponse(
        hold
            ? Stream<List<int>>.multi((controller) {
                exportListened = true;
                controller.add(NativeServer.zip.sublist(0, 4));
                controller.onCancel = () => exportCancelled = true;
              })
            : holdBeforeFirstChunk
            ? Stream<List<int>>.multi((controller) {
                exportListened = true;
                controller.onCancel = () => exportCancelled = true;
              })
            : fail
            ? Stream<List<int>>.multi((controller) {
                controller.add(NativeServer.zip.sublist(0, 4));
                controller.addError(http.ClientException('connection lost'));
                controller.close();
              })
            : Stream.value(NativeServer.zip),
        200,
        headers: {'content-type': 'application/zip'},
      );
    }
    return _problem(404, 'not-found');
  }
}
