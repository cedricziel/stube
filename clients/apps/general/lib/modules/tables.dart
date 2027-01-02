import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' show max;

import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:general/modules/chip_label.dart';
import 'package:general/modules/held_form.dart';
import 'package:material_ui/material_ui.dart' hide TableRow, TableCell;
import 'package:stube_core/stube_core.dart'
    show HouseholdMember, StubeProblem, newIdempotencyKey;
import 'package:stube_core/tables.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_module/stube_module.dart' show StubeClient;
import 'package:stube_ui/stube_ui.dart';

import '../texts/problem_words.dart';

part 'tables_copy.dart';
part 'tables_export.dart';
part 'tables_publication.dart';
part 'tables_share.dart';

/// Household Tables in Hub: discovery, schema editing, the grid and row editing.
class TablesModule implements host.NativeModule {
  /// Creates the native module.
  const TablesModule({this.saveDialog, this.held, this.account});

  /// Where an open row form waits while [account] signs in again.
  final HeldForm? held;

  /// The account the form belongs to, as the app stores it.
  final String? account;

  /// Where an export is offered; absent when the host has no save dialog.
  final host.SaveDialog? saveDialog;

  @override
  String get id => 'tables';

  @override
  String get contract => '^1';

  @override
  Widget build(BuildContext context, host.NativeModuleContext ctx) => _Tables(
    key: ObjectKey(ctx),
    ctx: ctx,
    saveDialog: saveDialog,
    held: held,
    account: account,
  );
}

enum _SchemaMode { renameTable, addField, renameField }

class _AppliedFilter {
  const _AppliedFilter(this.fieldId, this.value);
  final String fieldId;
  final String value;
}

class _Sort {
  const _Sort(this.fieldId, this.descending);
  final String fieldId;
  final bool descending;
}

/// What an open row form holds: the row as last read, what is typed, and the key that keeps a
/// repeated add from adding twice.
typedef _RowDraft = ({
  TableRow? row,
  Map<String, String> texts,
  Map<String, bool?> booleans,
  bool conflict,
  StubeProblem? gone,
  _DraftWrite create,
});

/// A row form and its table, as left to sign in again.
typedef _LeftRow = ({String tableId, String? appId, _RowDraft draft});

class _EditTarget {
  _EditTarget(this.row, {this.restore});
  final TableRow? row;

  /// What the form starts with, after signing in again.
  final _RowDraft? restore;

  /// Reads the open form.
  _RowDraft Function()? read;

  _RowDraft? get draft => read?.call() ?? restore;
}

String _localId(String id) =>
    id.length > 36 ? id.substring(id.length - 36) : id;

/// Keeps one create key per draft scope and serialized body until the replay window ends.
class _DraftWrite {
  static const _replayWindow = Duration(hours: 23);

  String? _scope;
  String? _body;
  String? _key;
  DateTime? _started;

  /// Returns the key for [body], or null when repeating it could duplicate the write.
  String? keyFor({required String scope, required Object body}) {
    final encoded = jsonEncode(body);
    final at = DateTime.now();
    final key = _key;
    if (key != null && _scope == scope && _body == encoded) {
      final age = at.difference(_started!);
      if (age.isNegative || age >= _replayWindow) return null;
      return key;
    }
    _scope = scope;
    _body = encoded;
    _key = newIdempotencyKey();
    _started = at;
    return _key;
  }
}

/// Whether access is gone. A 401 is not: a sign-in that has not ended keeps everything under
/// Hub's banner, and an ended one closes the module.
bool _isDenied(StubeProblem problem) =>
    problem.status == 403 || problem.status == 404;

enum _TablesText {
  couldNotLoadTable,
  couldNotLoadTables,
  couldNotLoadRows,
  couldNotOpenRow,
  noThousandsPoint,
  typeDate,
  typeNumber,
  valueTooLong,
  enterTableName,
  enterColumnName,
  nameTooLong,
  columnExists,
  retryExpired,
  couldNotSave,
  changedTable,
  changedRow,
  couldNotReloadTable,
  couldNotReloadRow,
  couldNotDelete,
}

String _tablesText(_TablesCopy copy, _TablesText text) => switch (text) {
  _TablesText.couldNotLoadTable => copy.couldNotLoadTable,
  _TablesText.couldNotLoadTables => copy.couldNotLoadTables,
  _TablesText.couldNotLoadRows => copy.couldNotLoadRows,
  _TablesText.couldNotOpenRow => copy.couldNotOpenRow,
  _TablesText.noThousandsPoint => copy.noThousandsPoint,
  _TablesText.typeDate => copy.typeDate,
  _TablesText.typeNumber => copy.typeNumber,
  _TablesText.valueTooLong => copy.valueTooLong,
  _TablesText.enterTableName => copy.enterTableName,
  _TablesText.enterColumnName => copy.enterColumnName,
  _TablesText.nameTooLong => copy.nameTooLong,
  _TablesText.columnExists => copy.columnExists,
  _TablesText.retryExpired => copy.retryExpired,
  _TablesText.couldNotSave => copy.couldNotSave,
  _TablesText.changedTable => copy.changedTable,
  _TablesText.changedRow => copy.changedRow,
  _TablesText.couldNotReloadTable => copy.couldNotReloadTable,
  _TablesText.couldNotReloadRow => copy.couldNotReloadRow,
  _TablesText.couldNotDelete => copy.couldNotDelete,
};

/// What is wrong with the trimmed [name] of a table or column, or null. The server counts
/// bytes, so an umlaut counts twice.
_TablesText? _nameProblem(String name, {required _TablesText ifEmpty}) {
  if (name.isEmpty) return ifEmpty;
  return utf8.encode(name).length > 256 ? _TablesText.nameTooLong : null;
}

/// Why the server refused, in the language of [copy].
String _problemText(_TablesCopy copy, StubeProblem problem) {
  if (copy.german || problem.type == 'urn:stube:problem:unauthenticated') {
    return problemWordsIn(copy.language, problem);
  }
  final errors = problem.extensions['errors'];
  if (errors is List) {
    for (final item in errors) {
      if (item is Map && item['detail'] is String) {
        return item['detail'] as String;
      }
    }
  }
  return problem.detail ?? problem.title;
}

/// What the server says about one field, or null.
String? _fieldErrorText(
  _TablesCopy copy,
  StubeProblem? problem,
  String fieldId,
) {
  if (problem == null) return null;
  final errors = problem.extensions['errors'];
  if (errors is! List) return null;
  for (final item in errors) {
    if (item is! Map) continue;
    final pointer = item['pointer'];
    final detail = item['detail'];
    if (detail is! String || pointer is! String) continue;
    if (pointer == '/cells/$fieldId' ||
        pointer == '/cells/$fieldId/value' ||
        pointer == '/name' ||
        pointer == '/title') {
      return copy.german ? copy.valueRefused : detail;
    }
  }
  return null;
}

/// What went wrong: the server's [problem], or what Hub knows itself.
String? _failureText(
  _TablesCopy copy,
  StubeProblem? problem,
  _TablesText? kind,
) {
  if (problem != null) return _problemText(copy, problem);
  return kind == null ? null : _tablesText(copy, kind);
}

StubeProblem _unavailable(String message) => StubeProblem(
  type: 'urn:stube:problem:unavailable',
  title: message,
  status: 503,
);

String? _tableIdFromPath(String path) {
  if (path == '/' || path.isEmpty) return null;
  final match = RegExp(r'^/table/([0-9a-fA-F-]{36})$').firstMatch(path);
  return match?.group(1)?.toLowerCase();
}

final _appIdPattern = RegExp(
  r'^stube:tables:app:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-'
  r'[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
);
final _appPathPattern = RegExp(
  r'^/app/(stube:tables:app:[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-'
  r'[89ab][0-9a-f]{3}-[0-9a-f]{12})$',
);
final _uuidPattern = RegExp(
  r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-'
  r'[0-9a-fA-F]{12}$',
);
const _notFoundProblem = StubeProblem(
  type: 'urn:stube:problem:not-found',
  title: 'Not found',
  status: 404,
);

bool _isAppId(String id) => _appIdPattern.hasMatch(id);
bool _isTableUuid(String id) => _uuidPattern.hasMatch(id);
bool _isAppPath(String path) => path.startsWith('/app/');
String? _appIdFromPath(String path) =>
    _appPathPattern.firstMatch(path)?.group(1);
String _localAppId(String id) => id.substring(id.length - 36);

enum _RouteKind { discovery, table, app }

({_RouteKind kind, String? appId, String? tableId}) _routeForPath(String path) {
  if (_isAppPath(path)) {
    return (kind: _RouteKind.app, appId: _appIdFromPath(path), tableId: null);
  }
  final tableId = _tableIdFromPath(path);
  if (tableId != null) {
    return (kind: _RouteKind.table, appId: null, tableId: tableId);
  }
  return (kind: _RouteKind.discovery, appId: null, tableId: null);
}

/// The keyboard for a value. The plain number pad of an iPhone has no minus, and only the decimal
/// sign of the phone's region, which need not be the one of the person's language.
TextInputType _keyboardFor(TableFieldKind kind) => switch (kind) {
  TableFieldKind.decimal => const TextInputType.numberWithOptions(
    signed: true,
    decimal: true,
  ),
  TableFieldKind.date => TextInputType.datetime,
  _ => TextInputType.text,
};

String _cellText(TableCell? cell) => switch (cell) {
  null => '',
  TableCellText(:final value) => value,
  TableCellDecimal(:final value) => value,
  TableCellDate(:final value) => value,
  TableCellBoolean(:final value) => value ? 'true' : 'false',
};

String _displayCell(TableCell? cell, _TablesCopy copy) => switch (cell) {
  null => '',
  TableCellBoolean(:final value) => value ? copy.yes : copy.no,
  TableCellText(:final value) => value,
  TableCellDecimal(:final value) => copy.shown(TableFieldKind.decimal, value),
  TableCellDate(:final value) => copy.shown(TableFieldKind.date, value),
};

({String title, String? fieldId}) _rowHeading(
  TableRow row,
  List<TableField> fields,
  _TablesCopy copy,
) {
  for (final field in fields) {
    final text = _displayCell(row.cells[field.id], copy);
    if (text.isNotEmpty) return (title: text, fieldId: field.id);
  }
  return (title: copy.blankRow, fieldId: null);
}

String _schemaTitle(_SchemaMode mode, _TablesCopy copy) => switch (mode) {
  _SchemaMode.renameTable => copy.renameTable,
  _SchemaMode.addField => copy.addColumn,
  _SchemaMode.renameField => copy.renameColumn,
};

String _schemaDescription(_SchemaMode mode, _TablesCopy copy) => switch (mode) {
  _SchemaMode.renameTable => copy.renameTableDescription,
  _SchemaMode.addField => copy.addColumnDescription,
  _SchemaMode.renameField => copy.renameColumnDescription,
};

class _Tables extends StatefulWidget {
  const _Tables({
    required this.ctx,
    this.saveDialog,
    this.held,
    this.account,
    super.key,
  });
  final host.NativeModuleContext ctx;
  final host.SaveDialog? saveDialog;
  final HeldForm? held;
  final String? account;

  @override
  State<_Tables> createState() => _TablesState();
}

class _TablesState extends State<_Tables> {
  TablesApi get _api => TablesApi(widget.ctx.api);
  late _TablesCopy _copy = _TablesCopy.of(widget.ctx.session.locale);

  late final StreamSubscription<host.ModuleRoute> _routes;
  late final AppLifecycleListener _lifecycle;
  final _filterController = TextEditingController();

  bool _ended = false;
  bool _started = false;
  bool _visible = false;
  int _listRun = 0;
  int _tableRun = 0;
  int _rowsRun = 0;
  int _openRowRun = 0;
  int _routeGeneration = 0;
  _RouteKind _routeKind = _RouteKind.discovery;

  List<HouseholdTable>? _tables;
  String? _routeTableId;
  String? _routeAppId;
  HouseholdTable? _table;
  _PublicationState _publication = const _PublicationState.unknown();
  int _publicationRun = 0;
  bool _loadingDetail = false;
  StubeProblem? _problem;
  _TablesText? _problemKind;
  StubeProblem? _notice;
  _TablesText? _noticeKind;
  StubeProblem? _listNotice;
  _TablesText? _listNoticeKind;
  bool _creating = false;
  bool _shareOpen = false;
  bool _exportOpen = false;
  Route<void>? _shareRoute;
  Route<void>? _exportRoute;
  final _exportControl = _ExportControl();

  List<TableRow>? _rows;
  String? _nextCursor;
  bool _rowsLoading = false;
  bool _loadingMore = false;
  bool _moreFailed = false;
  StubeProblem? _rowsProblem;
  // The table, filter and sort the shown rows were read with.
  Object? _rowsQuery;
  // Where the next of those rows begin. [_nextCursor] is null while a reload runs.
  String? _rowsCursor;
  // Whether they stay under a failure: only for the same query.
  bool _rowsKept = false;
  _TablesText? _rowsProblemKind;
  String? _openingRowId;

  _SchemaMode? _schemaMode;
  TableField? _schemaField;
  GlobalKey _schemaEditorKey = GlobalKey();
  bool _columnsOpen = false;
  _EditTarget? _editing;

  /// A form left to sign in again, until its own table opens, or until that table or the app
  /// it was opened by is refused.
  _LeftRow? _pending;

  /// What is left to the next page if the person signs in again now.
  Object? _left() {
    final draft = _editing?.draft;
    final tableId = _routeTableId;
    // What is open now is newer than what still waits.
    if (draft == null || tableId == null) return _pending;
    return (tableId: tableId, appId: _routeAppId, draft: draft);
  }

  bool _filterOpen = false;
  String _filterFieldId = '';
  String _filterText = '';
  _TablesText? _filterError;
  _AppliedFilter? _appliedFilter;

  bool _sortOpen = false;
  String _sortFieldId = '';
  bool _sortDescending = false;
  _Sort? _sort;

  bool _alive() => mounted && !_ended;
  bool get _inExplicitRoute => _routeKind != _RouteKind.discovery;
  bool get _hasRouteTarget => _routeTableId != null || _routeAppId != null;

  void _updateTables(VoidCallback update) => setState(update);

  /// What the frame was last told about its bar.
  bool? _coversBar;

  /// Tells Hub to leave out its own bar while an open table draws one.
  void _tellBar() {
    if (!mounted) return;
    final covers =
        !_ended &&
        _inExplicitRoute &&
        _table != null &&
        _problem == null &&
        _problemKind == null;
    if (covers == _coversBar) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) => _tellBar());
      return;
    }
    _coversBar = covers;
    StubePageBarNotification(covers: covers).dispatch(context);
  }

  /// Tells Hub which table or app is open.
  void _tellPage() {
    if (_ended || !mounted) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) => _tellPage());
      return;
    }
    final path = switch (_routeKind) {
      _ when _problem != null => '/',
      _RouteKind.app when _routeAppId != null => '/app/$_routeAppId',
      _RouteKind.table when _routeTableId != null => '/table/$_routeTableId',
      _ => '/',
    };
    if (path != widget.ctx.route.path) widget.ctx.navigate(path);
  }

  @override
  void setState(VoidCallback fn) {
    super.setState(fn);
    _tellBar();
    _tellPage();
  }

  @override
  void initState() {
    super.initState();
    SchedulerBinding.instance.addPostFrameCallback((_) => _tellBar());
    final route = _routeForPath(widget.ctx.route.path);
    _routeKind = route.kind;
    _routeAppId = route.appId;
    _routeTableId = route.tableId;
    _routes = widget.ctx.routeChanges.listen(_routeChanged);
    if (widget.account case final account?) {
      widget.held?.watch(account, widget.ctx.session.householdId, _left);
    }
    _lifecycle = AppLifecycleListener(
      onResume: () {
        if (_visible && _started) unawaited(_resync());
      },
    );
    unawaited(widget.ctx.disposed.then((_) => _mountEnded()));
  }

  void _mountEnded() {
    if (_ended) return;
    _ended = true;
    _listRun++;
    _tableRun++;
    _rowsRun++;
    _openRowRun++;
    _publicationRun++;
    _closeDialogs();
    if (mounted) {
      setState(() => _publication = const _PublicationState.unknown());
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final before = _copy;
    _copy = _TablesCopy.of(StubeLanguageScope.of(context).tag);
    if (_fieldOf(_filterFieldId) case final field?) {
      final text = _copy.retyped(field.kind, _filterText, before);
      if (text != _filterText) _filterController.text = _filterText = text;
    }
    final shown = TickerMode.valuesOf(context).enabled;
    if (shown && !_visible) {
      _visible = true;
      if (!_started) {
        _started = true;
        _start();
      } else {
        unawaited(_resync());
      }
    }
    _visible = shown;
  }

  @override
  void dispose() {
    _ended = true;
    widget.held?.unwatch(_left);
    _closeDialogs();
    _lifecycle.dispose();
    unawaited(_routes.cancel());
    _filterController.dispose();
    super.dispose();
  }

  void _start() {
    if (widget.account case final account?) {
      final was = widget.held?.take(account, widget.ctx.session.householdId);
      if (was is _LeftRow) _pending = was;
    }
    // Back to the form, from wherever Tables would have started.
    if (_pending case final left? when _routeKind == _RouteKind.discovery) {
      final appId = left.appId;
      unawaited(_openTable(appId == null ? left.tableId : null, appId: appId));
      unawaited(_loadList(quiet: true));
      return;
    }
    switch (_routeKind) {
      case _RouteKind.app:
        final appId = _routeAppId;
        if (appId == null) {
          _lose(_notFoundProblem);
          return;
        }
        unawaited(_openTable(null, appId: appId));
        unawaited(_loadList(quiet: true));
        return;
      case _RouteKind.table:
        final id = _routeTableId;
        if (id == null) {
          _lose(_notFoundProblem);
          return;
        }
        unawaited(_openTable(id));
        unawaited(_loadList(quiet: true));
        return;
      case _RouteKind.discovery:
        unawaited(_loadList());
        return;
    }
  }

  Future<void> _resync() async {
    if (!_alive()) return;
    switch (_routeKind) {
      case _RouteKind.app:
        final appId = _routeAppId;
        if (appId == null) {
          _lose(_notFoundProblem);
          return;
        }
        await _openTable(null, appId: appId, refresh: true);
        return;
      case _RouteKind.table:
        final id = _routeTableId;
        if (id == null) {
          _lose(_notFoundProblem);
          return;
        }
        await _openTable(id, refresh: true);
        return;
      case _RouteKind.discovery:
        await _loadList(quiet: _tables != null);
        return;
    }
  }

  void _routeChanged(host.ModuleRoute route) {
    if (!_alive()) return;
    final next = _routeForPath(route.path);
    final previous = _routeKind;
    _routeKind = next.kind;
    switch (next.kind) {
      case _RouteKind.app:
        final appId = next.appId;
        if (appId == null) {
          if (previous == _RouteKind.app &&
              _routeAppId == null &&
              _table == null &&
              _problem != null) {
            return;
          }
          _routeAppId = null;
          _routeTableId = null;
          _lose(_notFoundProblem);
          return;
        }
        if (previous == _RouteKind.app &&
            appId == _routeAppId &&
            (_table != null || _loadingDetail)) {
          return;
        }
        unawaited(_openTable(null, appId: appId));
        return;
      case _RouteKind.table:
        final id = next.tableId!;
        if (previous == _RouteKind.table &&
            id == _routeTableId &&
            (_table != null || _loadingDetail)) {
          return;
        }
        unawaited(_openTable(id));
        return;
      case _RouteKind.discovery:
        if (previous == _RouteKind.discovery && _table == null) return;
        _closeTable();
        unawaited(_loadList(quiet: _tables != null));
        return;
    }
  }

  void _closeTable() {
    _routeGeneration++;
    _tableRun++;
    _rowsRun++;
    _openRowRun++;
    _publicationRun++;
    _closeDialogs();
    setState(() {
      _routeKind = _RouteKind.discovery;
      _routeTableId = null;
      _routeAppId = null;
      _publication = const _PublicationState.unknown();
      _table = null;
      _loadingDetail = false;
      _problem = null;
      _problemKind = null;
      _notice = null;
      _noticeKind = null;
      _listNotice = null;
      _listNoticeKind = null;
      _rows = null;
      _nextCursor = null;
      _rowsLoading = false;
      _loadingMore = false;
      _moreFailed = false;
      _rowsProblem = null;
      _rowsProblemKind = null;
      _openingRowId = null;
      _editing = null;
      _schemaMode = null;
      _schemaField = null;
      _columnsOpen = false;
      _filterOpen = false;
      _sortOpen = false;
      _filterFieldId = '';
      _filterText = '';
      _filterError = null;
      _appliedFilter = null;
      _sortFieldId = '';
      _sortDescending = false;
      _sort = null;
      _shareOpen = false;
      _exportOpen = false;
      _filterController.clear();
    });
  }

  void _lose(StubeProblem problem) {
    if (!mounted) return;
    _listRun++;
    _tableRun++;
    _rowsRun++;
    _openRowRun++;
    _publicationRun++;
    _closeDialogs();
    // What still waits for the refused app or table goes with it.
    if (_pending case final left?
        when left.tableId == _routeTableId ||
            (_routeAppId != null && left.appId == _routeAppId)) {
      _pending = null;
    }
    setState(() {
      _problem = problem;
      _problemKind = null;
      _tables = <HouseholdTable>[];
      if (_routeKind == _RouteKind.app) {
        _routeTableId = null;
      }
      _publication = const _PublicationState.unknown();
      _table = null;
      _loadingDetail = false;
      _notice = null;
      _noticeKind = null;
      _listNotice = null;
      _listNoticeKind = null;
      _creating = false;
      _rows = null;
      _nextCursor = null;
      _rowsLoading = false;
      _loadingMore = false;
      _moreFailed = false;
      _rowsProblem = null;
      _rowsProblemKind = null;
      _openingRowId = null;
      _schemaMode = null;
      _schemaField = null;
      _columnsOpen = false;
      _editing = null;
      _filterOpen = false;
      _sortOpen = false;
      _filterFieldId = '';
      _filterText = '';
      _filterError = null;
      _appliedFilter = null;
      _sortFieldId = '';
      _sortDescending = false;
      _sort = null;
      _shareOpen = false;
      _exportOpen = false;
      _filterController.clear();
    });
  }

  Future<void> _loadList({bool quiet = false}) async {
    if (!_alive()) return;
    final run = ++_listRun;
    final route = _routeGeneration;
    if (!quiet) {
      setState(() {
        _problem = null;
        _problemKind = null;
        _tables = null;
        _notice = null;
        _noticeKind = null;
        _listNotice = null;
        _listNoticeKind = null;
      });
    }
    try {
      final page = await _api.listTables();
      if (!_alive() || run != _listRun || route != _routeGeneration) return;
      // The list is complete, so a table it lacks is deleted or no longer shared. A restored
      // form of it closes too, if the table answered first.
      final listed = {for (final table in page.items) _localId(table.id)};
      if (_pending case final left? when !listed.contains(left.tableId)) {
        _pending = null;
      }
      if (_editing?.restore != null && !listed.contains(_routeTableId)) {
        _lose(_notFoundProblem);
        return;
      }
      setState(() {
        _tables = page.items;
        _listNotice = null;
        _listNoticeKind = null;
        if (!_inExplicitRoute) {
          _problem = null;
          _problemKind = null;
        }
      });
    } on StubeProblem catch (e) {
      if (!_alive() || run != _listRun || route != _routeGeneration) return;
      if (_isDenied(e)) {
        _pending = null;
        _lose(e);
        return;
      }
      if (_inExplicitRoute) return;
      if (quiet && _tables != null) {
        setState(() {
          _listNotice = e;
          _listNoticeKind = null;
        });
        return;
      }
      setState(() {
        _problem = e;
        _problemKind = null;
      });
    } on Object {
      if (!_alive() || run != _listRun || route != _routeGeneration) return;
      if (_inExplicitRoute) return;
      if (quiet && _tables != null) {
        setState(() {
          _listNotice = null;
          _listNoticeKind = _TablesText.couldNotLoadTables;
        });
        return;
      }
      setState(() {
        _problem = null;
        _problemKind = _TablesText.couldNotLoadTables;
      });
    }
  }

  Future<void> _openTable(
    String? id, {
    bool refresh = false,
    String? appId,
  }) async {
    if (!_alive()) return;
    final localId = id == null ? null : _localId(id);
    final run = ++_tableRun;
    _publicationRun++;
    if (!refresh) {
      _routeGeneration++;
      _rowsRun++;
      _openRowRun++;
      _closeDialogs();
      setState(() {
        _routeKind = appId != null ? _RouteKind.app : _RouteKind.table;
        _routeTableId = localId;
        _routeAppId = appId;
        _publication = const _PublicationState.unknown();
        _problem = null;
        _problemKind = null;
        _loadingDetail = true;
        _notice = null;
        _noticeKind = null;
        _listNotice = null;
        _listNoticeKind = null;
        _table = null;
        _rows = null;
        _nextCursor = null;
        _rowsLoading = false;
        _loadingMore = false;
        _moreFailed = false;
        _rowsProblem = null;
        _rowsProblemKind = null;
        _openingRowId = null;
        _editing = null;
        _schemaMode = null;
        _schemaField = null;
        _columnsOpen = false;
        _filterOpen = false;
        _sortOpen = false;
        _filterFieldId = '';
        _filterText = '';
        _filterError = null;
        _appliedFilter = null;
        _sortFieldId = '';
        _sortDescending = false;
        _sort = null;
        _shareOpen = false;
        _exportOpen = false;
        _filterController.clear();
      });
    } else {
      setState(() {
        if (appId != null) {
          _routeKind = _RouteKind.app;
        } else if (_routeTableId != null) {
          _routeKind = _RouteKind.table;
        }
        _routeAppId = appId;
        _notice = null;
        _noticeKind = null;
        _problem = null;
        _problemKind = null;
        _loadingDetail = _table == null;
        if (_publication.kind != _PublicationKind.ready) {
          _publication = const _PublicationState.unknown();
        }
      });
    }
    var tableId = id;
    try {
      if (appId != null) {
        if (!_isAppId(appId)) {
          _routeAppId = null;
          _lose(_notFoundProblem);
          return;
        }
        final app = await _api.getTableApp(id: _localAppId(appId));
        if (!_alive() || run != _tableRun) return;
        if (app.id != appId || !_isTableUuid(app.tableId)) {
          _lose(_notFoundProblem);
          return;
        }
        tableId = app.tableId;
        setState(() => _publication = _PublicationState.ready(app));
      }
      if (tableId == null) {
        _lose(_notFoundProblem);
        return;
      }
      final table = await _api.getTable(id: _localId(tableId));
      if (!_alive() || run != _tableRun) return;
      final local = _localId(table.id);
      final previous = _table;
      final owner = table.role == TableRole.owner;
      final writer = table.role != TableRole.reader;
      if (!owner) _closeShare();
      setState(() {
        _routeTableId = local;
        _routeAppId = appId;
        _table = table;
        _problem = null;
        _problemKind = null;
        _loadingDetail = false;
        if (!owner) {
          _schemaMode = null;
          _schemaField = null;
          _columnsOpen = false;
          _shareOpen = false;
        }
        if (!writer) {
          if (previous == null || previous.role != TableRole.reader) {
            _editing = null;
          }
          _openingRowId = null;
        }
        final list = _tables;
        if (list != null) {
          final next = [...list];
          final index = next.indexWhere((t) => _localId(t.id) == local);
          if (index >= 0) {
            next[index] = table;
          } else {
            next.insert(0, table);
          }
          _tables = next;
        }
        if (_pending case final left? when left.tableId == local) {
          _pending = null;
          _editing = _EditTarget(left.draft.row, restore: left.draft);
        }
      });
      if (table.role == TableRole.owner) {
        unawaited(_loadPublication(local));
      } else {
        _publicationRun++;
        setState(() => _publication = const _PublicationState.ready(null));
      }
      await _loadRows(reset: true);
    } on StubeProblem catch (e) {
      if (!_alive() || run != _tableRun) return;
      if (_isDenied(e)) {
        final refused = tableId;
        if (refused != null && _pending?.tableId == _localId(refused)) {
          _pending = null;
        }
        _lose(e);
        return;
      }
      if (refresh && _table != null) {
        setState(() {
          _loadingDetail = false;
          _notice = e;
          _noticeKind = null;
          if (_table?.role == TableRole.owner &&
              _publication.kind == _PublicationKind.unknown) {
            _publication = const _PublicationState.failed();
          }
        });
        return;
      }
      setState(() {
        _loadingDetail = false;
        _problem = e;
        _problemKind = null;
      });
    } on Object {
      if (!_alive() || run != _tableRun) return;
      if (refresh && _table != null) {
        setState(() {
          _loadingDetail = false;
          _notice = null;
          _noticeKind = _TablesText.couldNotLoadTable;
          if (_table?.role == TableRole.owner &&
              _publication.kind == _PublicationKind.unknown) {
            _publication = const _PublicationState.failed();
          }
        });
        return;
      }
      setState(() {
        _loadingDetail = false;
        _problem = null;
        _problemKind = _TablesText.couldNotLoadTable;
      });
    }
  }

  Future<void> _loadRows({bool reset = true}) async {
    final table = _table;
    if (!_alive() || table == null) return;
    final run = reset ? ++_rowsRun : _rowsRun;
    if (!reset && (_nextCursor == null || _loadingMore)) return;
    if (reset) {
      setState(() {
        _rowsLoading = true;
        _rowsProblem = null;
        _rowsProblemKind = null;
        _moreFailed = false;
        _loadingMore = false;
        _nextCursor = null;
      });
    } else {
      setState(() {
        _loadingMore = true;
        _moreFailed = false;
      });
    }
    final filterField = _appliedFilter == null
        ? null
        : table.fields
              .where((f) => f.id == _appliedFilter!.fieldId)
              .firstOrNull;
    final sortField = _sort == null
        ? null
        : table.fields.where((f) => f.id == _sort!.fieldId).firstOrNull;
    final query = (
      table.id,
      filterField?.id,
      filterField == null ? null : _appliedFilter!.value,
      sortField?.id,
      sortField == null ? null : _sort!.descending,
    );
    void failed(StubeProblem? problem, _TablesText? kind) => setState(() {
      if (!reset) {
        _loadingMore = false;
        _moreFailed = true;
        return;
      }
      _rowsLoading = false;
      _rowsProblem = problem;
      _rowsProblemKind = kind;
      _rowsKept = _rows != null && _rowsQuery == query;
      if (_rowsKept) _nextCursor = _rowsCursor;
    });
    try {
      final page = await _api.listTableRows(
        id: _localId(table.id),
        filterField: filterField?.id,
        filterKind: filterField?.kind.wire,
        filterValue: filterField == null ? null : _appliedFilter!.value,
        sortField: sortField?.id,
        descending: sortField == null ? null : _sort!.descending,
        limit: 50,
        cursor: reset ? null : _nextCursor,
      );
      if (!_alive() || run != _rowsRun || _table?.id != table.id) {
        return;
      }
      setState(() {
        if (reset) {
          _rows = page.items;
          _rowsQuery = query;
          _rowsLoading = false;
        } else {
          final seen = {for (final row in _rows ?? const <TableRow>[]) row.id};
          _rows = [
            ...?_rows,
            ...page.items.where((row) => !seen.contains(row.id)),
          ];
          _loadingMore = false;
        }
        _nextCursor = _rowsCursor = page.nextCursor;
      });
    } on StubeProblem catch (e) {
      if (!_alive() || run != _rowsRun || _table?.id != table.id) return;
      if (_isDenied(e)) {
        _lose(e);
        return;
      }
      failed(e, null);
    } on Object {
      if (!_alive() || run != _rowsRun || _table?.id != table.id) return;
      failed(null, _TablesText.couldNotLoadRows);
    }
  }

  Future<void> _openRow(TableRow row) async {
    final table = _table;
    if (!_alive() || table == null || _openingRowId != null) return;
    final run = ++_openRowRun;
    setState(() {
      _openingRowId = row.id;
      _notice = null;
      _noticeKind = null;
    });
    try {
      final fresh = await _api.getTableRow(
        id: _localId(table.id),
        row: _localId(row.id),
      );
      if (!_alive() ||
          run != _openRowRun ||
          _table?.id != table.id ||
          _routeTableId == null) {
        return;
      }
      setState(() {
        _openingRowId = null;
        _editing = _EditTarget(fresh);
        _schemaMode = null;
        _schemaField = null;
        _columnsOpen = false;
        _filterOpen = false;
        _sortOpen = false;
      });
    } on StubeProblem catch (e) {
      if (!_alive() || run != _openRowRun) return;
      setState(() => _openingRowId = null);
      if (_isDenied(e)) {
        _lose(e);
        return;
      }
      setState(() {
        _notice = null;
        _noticeKind = _TablesText.couldNotOpenRow;
      });
    } on Object {
      if (!_alive() || run != _openRowRun) return;
      setState(() {
        _openingRowId = null;
        _notice = null;
        _noticeKind = _TablesText.couldNotOpenRow;
      });
    }
  }

  void _rowSaved(TableRow row) {
    if (!_alive()) return;
    final queried =
        _appliedFilter != null || _sort != null || _nextCursor != null;
    final staleReset = _rowsLoading;
    _rowsRun++;
    setState(() {
      _editing = null;
      _notice = null;
      _noticeKind = null;
      _rowsLoading = false;
      _loadingMore = false;
      if (!queried) {
        final rows = _rows ?? <TableRow>[];
        final index = rows.indexWhere((r) => r.id == row.id);
        _rows = index >= 0 ? ([...rows]..[index] = row) : [...rows, row];
      }
    });
    if (queried || staleReset) unawaited(_loadRows(reset: true));
  }

  void _rowDeleted(String id) {
    if (!_alive()) return;
    final queried =
        _appliedFilter != null || _sort != null || _nextCursor != null;
    final staleReset = _rowsLoading;
    _rowsRun++;
    setState(() {
      _editing = null;
      _notice = null;
      _noticeKind = null;
      _rowsLoading = false;
      _loadingMore = false;
      if (!queried) {
        _rows = _rows?.where((row) => row.id != id).toList();
      }
    });
    if (queried || staleReset) unawaited(_loadRows(reset: true));
  }

  void _rowRefreshed(TableRow row) {
    if (!_alive()) return;
    setState(() {
      final rows = _rows;
      if (rows != null) {
        _rows = [
          for (final current in rows) current.id == row.id ? row : current,
        ];
      }
    });
  }

  void _tableUpdated(HouseholdTable table) {
    if (!_alive()) return;
    _tableRun++;
    final wasOwner = _table?.role == TableRole.owner;
    final owner = table.role == TableRole.owner;
    if (!owner) {
      _closeShare();
      _publicationRun++;
    }
    setState(() {
      _table = table;
      _schemaMode = null;
      _schemaField = null;
      if (!owner) {
        _columnsOpen = false;
        _publication = const _PublicationState.ready(null);
      }
      _updateList(table);
    });
    if (owner && (!wasOwner || _publication.kind == _PublicationKind.unknown)) {
      _reloadPublication();
    }
  }

  void _tableRefreshed(HouseholdTable table) {
    if (!_alive()) return;
    _tableRun++;
    final wasOwner = _table?.role == TableRole.owner;
    final owner = table.role == TableRole.owner;
    if (!owner) {
      _closeShare();
      _publicationRun++;
      setState(() {
        _table = table;
        _schemaMode = null;
        _schemaField = null;
        _columnsOpen = false;
        _publication = const _PublicationState.ready(null);
        _updateList(table);
      });
      return;
    }
    setState(() {
      _table = table;
      _updateList(table);
    });
    if (!wasOwner || _publication.kind == _PublicationKind.unknown) {
      _reloadPublication();
    }
  }

  void _reloadPublication() {
    final id = _routeTableId;
    if (id != null) unawaited(_loadPublication(id));
  }

  void _updateList(HouseholdTable table) {
    final list = _tables;
    if (list == null) return;
    _tables = [
      for (final current in list)
        _localId(current.id) == _localId(table.id) ? table : current,
    ];
  }

  void _select(HouseholdTable table) {
    if (!_alive()) return;
    _closeEditingState();
    unawaited(_openTable(_localId(table.id)));
  }

  void _closeEditingState() {
    _filterController.clear();
    _editing = null;
    _schemaMode = null;
    _schemaField = null;
    _columnsOpen = false;
    _filterOpen = false;
    _sortOpen = false;
    _filterFieldId = '';
    _filterText = '';
    _filterError = null;
    _appliedFilter = null;
    _sortFieldId = '';
    _sortDescending = false;
    _sort = null;
  }

  void _openShare(HouseholdTable table) {
    if (_shareOpen || !_alive() || _table?.id != table.id) return;
    _shareOpen = true;
    final navigator = Navigator.of(context);
    late final DialogRoute<void> route;
    route = DialogRoute<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => StubeTranslated(
        child: _SharePanel(
          api: _api,
          client: widget.ctx.api,
          copy: _copy,
          table: table,
          accountId: widget.ctx.session.accountId,
          isCurrent: () =>
              _alive() &&
              _shareOpen &&
              _routeTableId != null &&
              _table?.id == table.id &&
              _table?.role == TableRole.owner,
          onUpdated: _tableRefreshed,
          onLost: _lose,
          onClose: _closeShare,
        ),
      ),
    );
    _shareRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_shareRoute == route) {
          _shareRoute = null;
          _shareOpen = false;
        }
      }),
    );
  }

  void _removeRoute(Route<void>? route) {
    if (route == null) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _removeRouteNow(route),
      );
    } else {
      _removeRouteNow(route);
    }
  }

  void _removeRouteNow(Route<void> route) {
    if (!route.isActive) return;
    final navigator = route.navigator;
    if (navigator == null) return;
    try {
      navigator.removeRoute(route);
    } on Object {
      // The navigator may be locked for another route or gone during teardown.
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _removeRouteNow(route),
      );
    }
  }

  void _closeShare() {
    if (!_shareOpen && _shareRoute == null) return;
    _shareOpen = false;
    final route = _shareRoute;
    _shareRoute = null;
    _removeRoute(route);
  }

  void _openExport(HouseholdTable table) {
    if (_exportOpen || !_alive() || _table?.id != table.id) return;
    _exportOpen = true;
    final navigator = Navigator.of(context);
    late final DialogRoute<void> route;
    route = DialogRoute<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => StubeTranslated(
        child: _ExportPanel(
          client: widget.ctx.api,
          copy: _copy,
          control: _exportControl,
          table: table,
          dialog: widget.saveDialog,
          isCurrent: () =>
              _alive() &&
              _exportOpen &&
              _routeTableId != null &&
              _table?.id == table.id,
          onLost: _lose,
          onClose: _closeExport,
        ),
      ),
    );
    _exportRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_exportRoute == route) {
          _exportRoute = null;
          _exportOpen = false;
        }
      }),
    );
  }

  void _closeExport() {
    if (!_exportOpen && _exportRoute == null) return;
    _exportOpen = false;
    final route = _exportRoute;
    _exportRoute = null;
    _exportControl.cancel();
    _removeRoute(route);
  }

  void _closeDialogs() {
    _closeShare();
    _closeExport();
  }

  void _back() {
    if (!_alive()) return;
    _closeDialogs();
    _closeTable();
    unawaited(_loadList(quiet: _tables != null));
  }

  TableField? _fieldOf(String id) =>
      _table?.fields.where((f) => f.id == id).firstOrNull;

  void _applyFilter() {
    if (_table == null) return;
    final field = _fieldOf(_filterFieldId);
    final raw = _filterText.trim();
    if (field == null || raw.isEmpty) {
      setState(() {
        _appliedFilter = null;
        _filterOpen = false;
        _filterError = null;
      });
      unawaited(_loadRows(reset: true));
      return;
    }
    final typed = _copy.typed(field.kind, raw);
    if (typed.problem case final problem?) {
      setState(() => _filterError = problem);
      return;
    }
    setState(() {
      _appliedFilter = _AppliedFilter(field.id, typed.text);
      _filterOpen = false;
      _filterError = null;
    });
    unawaited(_loadRows(reset: true));
  }

  void _clearFilter() {
    setState(() {
      _appliedFilter = null;
      _filterFieldId = '';
      _filterText = '';
      _filterError = null;
      _filterController.clear();
      _filterOpen = false;
    });
    unawaited(_loadRows(reset: true));
  }

  void _applySort() {
    final table = _table;
    if (table == null) return;
    final field = table.fields.where((f) => f.id == _sortFieldId).firstOrNull;
    setState(() {
      _sort = field == null ? null : _Sort(field.id, _sortDescending);
      _sortOpen = false;
    });
    unawaited(_loadRows(reset: true));
  }

  void _openFilter() {
    setState(() {
      _filterOpen = !_filterOpen;
      _sortOpen = false;
      if (_filterOpen) {
        if (_appliedFilter case final applied?) {
          _filterFieldId = applied.fieldId;
          final kind = _fieldOf(applied.fieldId)?.kind ?? TableFieldKind.text;
          _filterText = _copy.shown(kind, applied.value);
          _filterError = null;
        }
        _filterController.text = _filterText;
      }
    });
  }

  void _openSort() {
    setState(() {
      _sortOpen = !_sortOpen;
      _filterOpen = false;
      if (_sortOpen) {
        _sortFieldId = _sort?.fieldId ?? _sortFieldId;
        _sortDescending = _sort?.descending ?? _sortDescending;
      }
    });
  }

  void _openSchema(_SchemaMode mode, {TableField? field}) {
    if (!_alive()) return;
    final sameTarget = _schemaMode == mode && _schemaField?.id == field?.id;
    _openRowRun++;
    setState(() {
      _openingRowId = null;
      _schemaMode = mode;
      _schemaField = field;
      if (!sameTarget) _schemaEditorKey = GlobalKey();
      _filterOpen = false;
      _sortOpen = false;
    });
  }

  String? _noticeFor(_TablesCopy copy) =>
      _failureText(copy, _notice, _noticeKind);

  String? _listNoticeFor(_TablesCopy copy) =>
      _failureText(copy, _listNotice, _listNoticeKind);

  @override
  Widget build(BuildContext context) {
    if (_ended) return const SizedBox.shrink();
    final copy = _copy;
    final localProblem = _problemKind == null
        ? null
        : _tablesText(copy, _problemKind!);
    final problem =
        _problem ?? (localProblem == null ? null : _unavailable(localProblem));
    if (problem != null) {
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      void retry() {
        setState(() {
          _problem = null;
          _problemKind = null;
        });
        final appId = _routeAppId;
        final id = _routeTableId;
        if (appId != null) {
          unawaited(_openTable(null, appId: appId));
        } else if (id != null) {
          unawaited(_openTable(id));
        } else {
          unawaited(_loadList());
        }
      }

      final sharedRetry = switch (problem.type) {
        'urn:stube:problem:forbidden' ||
        'urn:stube:problem:not-found' ||
        'urn:stube:problem:conflict' => false,
        _ => true,
      };
      final routeDenied =
          _hasRouteTarget &&
          _problem != null &&
          (_problem!.status == 403 || _problem!.status == 404) &&
          !sharedRetry;
      return Material(
        color: Theme.of(context).colorScheme.surface,
        child: Column(
          children: [
            Expanded(
              child: StubeProblemView(
                problem: problem,
                unanswered: localProblem,
                onRetry: retry,
              ),
            ),
            if (routeDenied)
              Padding(
                padding: EdgeInsets.only(bottom: tokens.space6),
                child: FilledButton.tonal(
                  onPressed: retry,
                  child: Text(StubeTexts.ofScreen(context).retry),
                ),
              ),
          ],
        ),
      );
    }
    if (_inExplicitRoute) {
      final table = _table;
      if (table == null) {
        return Center(child: StubeLoading(label: copy.loadingTable));
      }
      return _buildTable(context, copy, table);
    }
    final tables = _tables;
    if (tables == null) {
      return Center(child: StubeLoading(label: copy.loadingTables));
    }
    return Material(
      color: Theme.of(context).colorScheme.surface,
      child: _buildDiscovery(context, copy, tables),
    );
  }

  Widget _noticeBlock(String? notice) => notice == null
      ? const SizedBox.shrink()
      : Padding(
          padding: EdgeInsets.only(
            bottom: Theme.of(context).extension<StubeTokens>()!.space3,
          ),
          child: Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: notice),
          ),
        );

  Widget _buildDiscovery(
    BuildContext context,
    _TablesCopy copy,
    List<HouseholdTable> tables,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return StubeReadableList(
      padding: EdgeInsets.all(tokens.space4),
      children: [
        Wrap(
          spacing: tokens.space2,
          runSpacing: tokens.space2,
          children: [
            OutlinedButton(
              onPressed: () => unawaited(_loadList(quiet: true)),
              child: Text(copy.refresh),
            ),
            FilledButton(
              onPressed: () => setState(() {
                _creating = true;
                _notice = null;
                _noticeKind = null;
                _listNotice = null;
                _listNoticeKind = null;
              }),
              child: Text(copy.newTable),
            ),
          ],
        ),
        SizedBox(height: tokens.space4),
        if (_creating)
          _CreateTableForm(
            key: const ValueKey('create-table'),
            client: widget.ctx.api,
            copy: copy,
            isCurrent: () =>
                _alive() &&
                !_inExplicitRoute &&
                _problem == null &&
                _problemKind == null,
            onCancel: () {
              if (mounted) setState(() => _creating = false);
            },
            onCreated: (table) {
              if (!_alive()) return;
              setState(() {
                _creating = false;
                _tables = [
                  table,
                  for (final current in _tables ?? const <HouseholdTable>[])
                    if (_localId(current.id) != _localId(table.id)) current,
                ];
              });
              _select(table);
            },
            onLost: _lose,
          ),
        if (_creating) SizedBox(height: tokens.space4),
        _noticeBlock(_listNoticeFor(copy)),
        _noticeBlock(_noticeFor(copy)),
        if (tables.isEmpty) ...[
          // A list that did not load is not an empty one.
          if (_listNoticeFor(copy) == null)
            StubeEmptyState(
              icon: 'grid',
              title: copy.noTablesTitle,
              description: copy.noTablesDescription,
            ),
        ] else
          Card(
            margin: EdgeInsets.zero,
            child: Column(
              children: [
                for (final (index, table) in tables.indexed) ...[
                  if (index > 0) const Divider(height: 1),
                  ListTile(
                    key: ValueKey('table-${table.id}'),
                    leading: const StubeIcon('grid'),
                    title: Text(table.title),
                    subtitle: Text(copy.role(table.role.wire)),
                    trailing: const StubeIcon('chevron-right'),
                    onTap: () => _select(table),
                  ),
                ],
              ],
            ),
          ),
      ],
    );
  }

  Widget _buildTable(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final editing = _editing;
    final owner = table.role == TableRole.owner;
    final writer = table.role != TableRole.reader;
    Widget page(Widget body) => _tablePage(context, copy, table, body);
    if (editing != null) {
      return page(
        StubeReadableList(
          padding: EdgeInsets.all(tokens.space4),
          children: [
            _noticeBlock(_noticeFor(copy)),
            _RowEditor(
              key: ValueKey('editor-${editing.row?.id ?? 'new'}'),
              api: _api,
              client: widget.ctx.api,
              copy: copy,
              table: table,
              row: editing.row,
              target: editing,
              isCurrent: () =>
                  _alive() &&
                  _routeTableId != null &&
                  _table?.id == table.id &&
                  identical(_editing, editing),
              onClose: () {
                if (mounted) setState(() => _editing = null);
              },
              onSaved: _rowSaved,
              onDeleted: _rowDeleted,
              onRefreshed: _rowRefreshed,
              onLost: _lose,
            ),
          ],
        ),
      );
    }
    final fields = table.fields;
    return page(
      NotificationListener<ScrollNotification>(
        onNotification: (notification) {
          if (_nextCursor != null &&
              !_loadingMore &&
              !_moreFailed &&
              notification.metrics.extentAfter < 200) {
            unawaited(_loadRows(reset: false));
          }
          return false;
        },
        child: ListView(
          padding: EdgeInsets.all(tokens.space4),
          children: [
            _noticeBlock(_noticeFor(copy)),
            if (writer) ...[
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: FilledButton(
                  style: touchTarget(),
                  onPressed: _startRow,
                  child: Text(copy.newRow),
                ),
              ),
              SizedBox(height: tokens.space3),
            ],
            if (fields.isNotEmpty) ...[
              _buildChips(context, copy, owner: owner),
              if (_filterOpen) _buildFilterPanel(context, copy, table),
              if (_sortOpen) _buildSortPanel(context, copy, table),
            ],
            if (owner) _buildColumns(context, copy, table),
            if (_publication.stale ||
                ((_rowsProblem != null || _rowsProblemKind != null) &&
                    _rowsKept))
              StubeStaleNotice(
                onRetry: () {
                  if (_publication.stale) _reloadPublication();
                  if (_rowsProblem != null || _rowsProblemKind != null) {
                    unawaited(_loadRows(reset: true));
                  }
                },
              ),
            if ((_rowsProblem != null || _rowsProblemKind != null) &&
                !_rowsKept)
              StubeProblemView(
                problem:
                    _rowsProblem ??
                    _unavailable(_tablesText(copy, _rowsProblemKind!)),
                unanswered: _rowsProblemKind == null
                    ? null
                    : _tablesText(copy, _rowsProblemKind!),
                onRetry: () => unawaited(_loadRows(reset: true)),
              )
            else if (_rowsLoading && _rows == null)
              Center(child: StubeLoading(label: copy.loadingRows))
            else if ((_rows ?? const <TableRow>[]).isEmpty)
              StubeEmptyState(
                icon: 'grid',
                title: copy.noRowsTitle,
                description: writer ? copy.noRowsWriter : copy.noRowsReader,
              )
            else ...[
              if (fields.isNotEmpty &&
                  MediaQuery.sizeOf(context).width >= tokens.breakpointCompact)
                _buildWideRows(context, copy, table, _rows!)
              else
                _buildCompactRows(context, copy, table, _rows!),
              if (_moreFailed) ...[
                SizedBox(height: tokens.space3),
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(message: copy.rowsMoreFailed),
                ),
                TextButton(
                  onPressed: () => unawaited(_loadRows(reset: false)),
                  child: Text(copy.tryAgain),
                ),
              ] else if (_nextCursor != null)
                Padding(
                  padding: EdgeInsets.symmetric(vertical: tokens.space2),
                  child: OutlinedButton(
                    onPressed: _loadingMore
                        ? null
                        : () => unawaited(_loadRows(reset: false)),
                    child: Text(
                      _loadingMore ? copy.loadingMore : copy.loadMore,
                    ),
                  ),
                ),
            ],
          ],
        ),
      ),
    );
  }

  void _startRow() {
    _openRowRun++;
    setState(() {
      _openingRowId = null;
      _editing = _EditTarget(null);
      _schemaMode = null;
      _columnsOpen = false;
      _filterOpen = false;
      _sortOpen = false;
    });
  }

  /// [body] under the bar of a page opened from the list of tables. The bar holds what is done
  /// with the whole table.
  Widget _tablePage(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
    Widget body,
  ) {
    final viewing = _editing == null;
    final owner = viewing && table.role == TableRole.owner;
    Widget bar([StubeBarAction? app]) => StubePageBar(
      title: table.title,
      backLabel: copy.allTables,
      onBack: viewing ? _back : null,
      actions: [
        _menuEntry(copy.refresh, _refreshTable),
        if (owner) _menuEntry(copy.share, () => _openShare(table)),
        if (viewing) _menuEntry(copy.export, () => _openExport(table)),
        ?app,
      ],
    );
    return Scaffold(
      appBar: PreferredSize(
        preferredSize: const Size.fromHeight(kToolbarHeight),
        child: owner ? _publicationControls(copy, table, bar) : bar(),
      ),
      body: body,
    );
  }

  void _refreshTable() {
    final appId = _routeAppId;
    final id = _routeTableId;
    if (appId != null) {
      unawaited(_openTable(null, appId: appId, refresh: true));
    } else if (id != null) {
      unawaited(_openTable(id, refresh: true));
    }
  }

  /// One row of chips, each of which opens its panel and says when it is in use.
  Widget _buildChips(
    BuildContext context,
    _TablesCopy copy, {
    required bool owner,
  }) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final filtered = _fieldOf(_appliedFilter?.fieldId ?? '');
    final sorted = _fieldOf(_sort?.fieldId ?? '');
    Widget chip(
      String label, {
      required bool selected,
      required bool open,
      required VoidCallback onTap,
    }) => MergeSemantics(
      child: Semantics(
        expanded: open,
        child: FilterChip(
          label: ChipLabel(label),
          selected: selected,
          onSelected: (_) => onTap(),
        ),
      ),
    );
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space3),
      child: Wrap(
        spacing: tokens.space2,
        runSpacing: tokens.space2,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          chip(
            filtered == null ? copy.filter : copy.filteredBy(filtered.name),
            selected: filtered != null,
            open: _filterOpen,
            onTap: _openFilter,
          ),
          chip(
            sorted == null ? copy.sort : copy.sortedBy(sorted.name),
            selected: sorted != null,
            open: _sortOpen,
            onTap: _openSort,
          ),
          if (owner)
            chip(
              copy.columns,
              selected: _columnsShown,
              open: _columnsShown,
              onTap: _toggleColumns,
            ),
          if (_appliedFilter != null)
            TextButton(onPressed: _clearFilter, child: Text(copy.clearFilter)),
        ],
      ),
    );
  }

  bool get _columnsShown => _columnsOpen || _schemaMode != null;

  void _toggleColumns() => setState(() {
    _columnsOpen = !_columnsShown;
    _schemaMode = null;
    _schemaField = null;
  });

  Widget _buildFilterPanel(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space3),
      child: Card(
        margin: EdgeInsets.zero,
        child: Padding(
          padding: EdgeInsets.all(tokens.space3),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(copy.filter, style: theme.textTheme.titleSmall),
              SizedBox(height: tokens.space2),
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  for (final field in table.fields)
                    ChoiceChip(
                      label: ChipLabel(field.name),
                      selected: _filterFieldId == field.id,
                      onSelected: (_) => setState(() {
                        _filterFieldId = field.id;
                        _filterText = '';
                        _filterError = null;
                        _filterController.clear();
                      }),
                    ),
                ],
              ),
              SizedBox(height: tokens.space3),
              if (_fieldOf(_filterFieldId)?.kind == TableFieldKind.boolean) ...[
                Text(copy.filterValue, style: theme.textTheme.labelLarge),
                SizedBox(height: tokens.space1),
                Wrap(
                  spacing: tokens.space2,
                  runSpacing: tokens.space2,
                  children: [
                    for (final (value, label) in [
                      ('true', copy.yes),
                      ('false', copy.no),
                    ])
                      ChoiceChip(
                        label: ChipLabel(label),
                        selected: _filterText == value,
                        onSelected: (_) => setState(() => _filterText = value),
                      ),
                  ],
                ),
              ] else
                TextField(
                  // An open keyboard does not change with the kind; a new field asks for its own.
                  key: ValueKey(_fieldOf(_filterFieldId)?.kind),
                  controller: _filterController,
                  keyboardType: _keyboardFor(
                    _fieldOf(_filterFieldId)?.kind ?? TableFieldKind.text,
                  ),
                  enabled: _filterFieldId.isNotEmpty,
                  decoration: InputDecoration(
                    labelText: copy.filterValue,
                    errorText: _filterError == null
                        ? null
                        : _tablesText(copy, _filterError!),
                    errorMaxLines: 4,
                  ),
                  onChanged: (value) => _filterText = value,
                  onSubmitted: (_) => _applyFilter(),
                ),
              SizedBox(height: tokens.space2),
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  FilledButton(
                    onPressed: _applyFilter,
                    child: Text(copy.apply),
                  ),
                  TextButton(
                    onPressed: () => setState(() => _filterOpen = false),
                    child: Text(copy.cancel),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildSortPanel(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space3),
      child: Card(
        margin: EdgeInsets.zero,
        child: Padding(
          padding: EdgeInsets.all(tokens.space3),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(copy.sort, style: theme.textTheme.titleSmall),
              SizedBox(height: tokens.space2),
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  ChoiceChip(
                    label: ChipLabel(copy.defaultOrder),
                    selected: _sortFieldId.isEmpty,
                    onSelected: (_) => setState(() => _sortFieldId = ''),
                  ),
                  for (final field in table.fields)
                    ChoiceChip(
                      label: ChipLabel(field.name),
                      selected: _sortFieldId == field.id,
                      onSelected: (_) =>
                          setState(() => _sortFieldId = field.id),
                    ),
                ],
              ),
              SizedBox(height: tokens.space2),
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  ChoiceChip(
                    label: ChipLabel(copy.ascending),
                    selected: !_sortDescending,
                    onSelected: (_) => setState(() => _sortDescending = false),
                  ),
                  ChoiceChip(
                    label: ChipLabel(copy.descending),
                    selected: _sortDescending,
                    onSelected: (_) => setState(() => _sortDescending = true),
                  ),
                ],
              ),
              SizedBox(height: tokens.space2),
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  FilledButton(onPressed: _applySort, child: Text(copy.apply)),
                  TextButton(
                    onPressed: () => setState(() => _sortOpen = false),
                    child: Text(copy.cancel),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _schemaFieldsEditor(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final mode = _schemaMode;
    if (mode == null) return const SizedBox.shrink();
    return Padding(
      padding: EdgeInsets.only(top: tokens.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _SchemaEditor(
            key: _schemaEditorKey,
            api: _api,
            copy: copy,
            table: table,
            mode: mode,
            field: _schemaField,
            isCurrent: () =>
                _alive() && _routeTableId != null && _table?.id == table.id,
            onClose: () {
              if (mounted) {
                setState(() {
                  _schemaMode = null;
                  _schemaField = null;
                });
              }
            },
            onDone: _tableUpdated,
            onRefreshed: _tableRefreshed,
            onLost: _lose,
          ),
        ],
      ),
    );
  }

  Widget _columnList(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    return Wrap(
      spacing: tokens.space2,
      runSpacing: tokens.space2,
      children: [
        for (final field in table.fields)
          Container(
            padding: EdgeInsets.symmetric(
              horizontal: tokens.space2,
              vertical: tokens.space1,
            ),
            decoration: BoxDecoration(
              border: Border.all(color: theme.colorScheme.outlineVariant),
              borderRadius: BorderRadius.circular(tokens.radiusSm),
            ),
            child: Wrap(
              spacing: tokens.space1,
              runSpacing: tokens.space1,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(field.name, style: theme.textTheme.labelLarge),
                Text(
                  copy.kind(field.kind.wire),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
                TextButton(
                  onPressed: () =>
                      _openSchema(_SchemaMode.renameField, field: field),
                  child: Semantics(
                    label: copy.renameField(field.name),
                    excludeSemantics: true,
                    child: Text(copy.rename),
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }

  Widget _buildColumns(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    if (table.fields.isEmpty) {
      return Padding(
        padding: EdgeInsets.only(bottom: tokens.space3),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Wrap(
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                OutlinedButton(
                  onPressed: () => _openSchema(_SchemaMode.addField),
                  child: Text(copy.addColumn),
                ),
                OutlinedButton(
                  onPressed: () => _openSchema(_SchemaMode.renameTable),
                  child: Text(copy.renameTable),
                ),
              ],
            ),
            _schemaFieldsEditor(context, copy, table),
            SizedBox(height: tokens.space2),
            Text(copy.addColumnsFirst, style: theme.textTheme.bodyMedium),
          ],
        ),
      );
    }
    if (!_columnsShown) return const SizedBox.shrink();
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space3),
      child: Card(
        margin: EdgeInsets.zero,
        child: Padding(
          padding: EdgeInsets.all(tokens.space3),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: tokens.space2,
                runSpacing: tokens.space2,
                children: [
                  OutlinedButton(
                    onPressed: () => _openSchema(_SchemaMode.addField),
                    child: Text(copy.addColumn),
                  ),
                  OutlinedButton(
                    onPressed: () => _openSchema(_SchemaMode.renameTable),
                    child: Text(copy.renameTable),
                  ),
                ],
              ),
              _schemaFieldsEditor(context, copy, table),
              SizedBox(height: tokens.space2),
              _columnList(context, copy, table),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildWideRows(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
    List<TableRow> rows,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return LayoutBuilder(
      builder: (context, constraints) => SingleChildScrollView(
        key: const ValueKey('tables-wide-scroll'),
        scrollDirection: Axis.horizontal,
        child: ConstrainedBox(
          constraints: BoxConstraints(minWidth: constraints.maxWidth),
          child: DataTable(
            showCheckboxColumn: false,
            columnSpacing: tokens.space4,
            horizontalMargin: tokens.space2,
            columns: [
              for (final field in table.fields)
                DataColumn(label: Text(field.name)),
            ],
            rows: [
              for (final row in rows)
                DataRow(
                  key: ValueKey('row-${row.id}'),
                  onSelectChanged: (_) => unawaited(_openRow(row)),
                  cells: [
                    for (final field in table.fields)
                      DataCell(
                        Text(
                          _displayCell(row.cells[field.id], copy),
                          semanticsLabel: _displayCell(
                            row.cells[field.id],
                            copy,
                          ),
                        ),
                      ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildCompactRows(
    BuildContext context,
    _TablesCopy copy,
    HouseholdTable table,
    List<TableRow> rows,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    Widget rowTile(TableRow row) {
      final heading = _rowHeading(row, table.fields, copy);
      final details = [
        for (final field in table.fields)
          if (field.id != heading.fieldId)
            if (_displayCell(row.cells[field.id], copy) case final value
                when value.isNotEmpty)
              '${field.name}: $value',
      ];
      return ListTile(
        key: ValueKey('row-${row.id}'),
        leading: const StubeIcon('list'),
        title: Text(heading.title),
        subtitle: details.isEmpty
            ? null
            : Text(
                details.join(' · '),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
        trailing: _openingRowId == row.id
            ? SizedBox.square(
                dimension: tokens.iconSm,
                child: const CircularProgressIndicator(strokeWidth: 2),
              )
            : const StubeIcon('chevron-right'),
        onTap: _openingRowId != null ? null : () => unawaited(_openRow(row)),
      );
    }

    return Card(
      margin: EdgeInsets.zero,
      child: Column(
        children: [
          for (final (index, row) in rows.indexed) ...[
            if (index > 0) const Divider(height: 1),
            rowTile(row),
          ],
        ],
      ),
    );
  }
}

class _CreateTableForm extends StatefulWidget {
  const _CreateTableForm({
    required this.client,
    required this.copy,
    required this.isCurrent,
    required this.onCreated,
    required this.onLost,
    required this.onCancel,
    super.key,
  });

  final StubeClient client;
  final _TablesCopy copy;
  final bool Function() isCurrent;
  final ValueChanged<HouseholdTable> onCreated;
  final void Function(StubeProblem) onLost;
  final VoidCallback onCancel;

  @override
  State<_CreateTableForm> createState() => _CreateTableFormState();
}

class _CreateTableFormState extends State<_CreateTableForm> {
  final _name = TextEditingController();
  final _draft = _DraftWrite();
  bool _busy = false;
  _TablesText? _failedKind;
  StubeProblem? _failedServer;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    if (_busy) return;
    final title = _name.text.trim();
    final wrong = _nameProblem(title, ifEmpty: _TablesText.enterTableName);
    if (wrong != null) {
      setState(() {
        _failedKind = wrong;
        _failedServer = null;
      });
      return;
    }
    final body = TableTitle(title: title);
    final key = _draft.keyFor(scope: 'create-table', body: body);
    if (key == null) {
      setState(() {
        _failedKind = _TablesText.retryExpired;
        _failedServer = null;
      });
      return;
    }
    setState(() {
      _busy = true;
      _failedKind = null;
      _failedServer = null;
    });
    try {
      final table = await TablesApi(widget.client.forMutation(key))
          .createTable(body: body);
      if (!mounted || !widget.isCurrent()) return;
      widget.onCreated(table);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      setState(() {
        _failedKind = null;
        _failedServer = e;
      });
    } on Object {
      if (!mounted || !widget.isCurrent()) return;
      setState(() {
        _failedKind = _TablesText.couldNotSave;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final copy = widget.copy;
    final failed = _failureText(copy, _failedServer, _failedKind);
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: EdgeInsets.all(tokens.space3),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(copy.newTable, style: Theme.of(context).textTheme.titleMedium),
            SizedBox(height: tokens.space1),
            Text(copy.onlyYouSee),
            SizedBox(height: tokens.space3),
            TextField(
              controller: _name,
              enabled: !_busy,
              autofocus: true,
              decoration: InputDecoration(
                labelText: copy.tableName,
                errorText: failed,
                errorMaxLines: 4,
              ),
              onSubmitted: (_) => unawaited(_create()),
            ),
            SizedBox(height: tokens.space2),
            Wrap(
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                FilledButton(
                  onPressed: _busy ? null : () => unawaited(_create()),
                  child: Text(_busy ? copy.loadingTable : copy.createTable),
                ),
                TextButton(
                  onPressed: _busy ? null : widget.onCancel,
                  child: Text(copy.cancel),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _SchemaEditor extends StatefulWidget {
  const _SchemaEditor({
    required this.api,
    required this.copy,
    required this.table,
    required this.mode,
    required this.field,
    required this.isCurrent,
    required this.onDone,
    required this.onRefreshed,
    required this.onClose,
    required this.onLost,
    super.key,
  });

  final TablesApi api;
  final _TablesCopy copy;
  final HouseholdTable table;
  final _SchemaMode mode;
  final TableField? field;
  final bool Function() isCurrent;
  final ValueChanged<HouseholdTable> onDone;
  final ValueChanged<HouseholdTable> onRefreshed;
  final VoidCallback onClose;
  final void Function(StubeProblem) onLost;

  @override
  State<_SchemaEditor> createState() => _SchemaEditorState();
}

class _SchemaEditorState extends State<_SchemaEditor> {
  late final TextEditingController _name;
  late HouseholdTable _base;
  TableFieldKind _kind = TableFieldKind.text;
  bool _busy = false;
  bool _reloading = false;
  bool _conflict = false;
  _TablesText? _failedKind;
  StubeProblem? _failedServer;

  /// What is wrong with the typed name.
  _TablesText? _nameKind;
  StubeProblem? _refused;

  @override
  void initState() {
    super.initState();
    _base = widget.table;
    final initial = switch (widget.mode) {
      _SchemaMode.renameTable => widget.table.title,
      _SchemaMode.renameField => widget.field?.name ?? '',
      _SchemaMode.addField => '',
    };
    _name = TextEditingController(text: initial);
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (_busy || _reloading || _conflict) return;
    final name = _name.text.trim();
    final columns = widget.mode != _SchemaMode.renameTable;
    final taken =
        columns &&
        _base.fields.any((f) => f.id != widget.field?.id && f.name == name);
    final wrong =
        _nameProblem(
          name,
          ifEmpty: columns
              ? _TablesText.enterColumnName
              : _TablesText.enterTableName,
        ) ??
        (taken ? _TablesText.columnExists : null);
    if (wrong != null) {
      setState(() {
        _nameKind = wrong;
        _failedKind = null;
        _failedServer = null;
      });
      return;
    }
    setState(() {
      _busy = true;
      _nameKind = null;
      _failedKind = null;
      _failedServer = null;
      _refused = null;
    });
    final id = _localId(_base.id);
    final ifMatch = '"${_base.revision}"';
    try {
      final updated = switch (widget.mode) {
        _SchemaMode.renameTable => await widget.api.renameTable(
          id: id,
          ifMatch: ifMatch,
          body: TableTitle(title: name),
        ),
        _SchemaMode.addField => await widget.api.addTableField(
          id: id,
          ifMatch: ifMatch,
          body: NewTableField(kind: _kind, name: name),
        ),
        _SchemaMode.renameField => await widget.api.renameTableField(
          id: id,
          field: _localId(widget.field!.id),
          ifMatch: ifMatch,
          body: TableFieldName(name: name),
        ),
      };
      if (!mounted || !widget.isCurrent()) return;
      widget.onDone(updated);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      if (e.status == 412) {
        setState(() {
          _conflict = true;
          _failedKind = _TablesText.changedTable;
          _failedServer = null;
        });
        return;
      }
      setState(() {
        _refused = e;
        _failedKind = null;
        _failedServer = e;
      });
    } on Object {
      if (!mounted || !widget.isCurrent()) return;
      setState(() {
        _failedKind = _TablesText.couldNotSave;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _busy = false);
    }
  }

  Future<void> _reload() async {
    if (_reloading || _busy) return;
    setState(() {
      _reloading = true;
      _failedKind = null;
      _failedServer = null;
      _refused = null;
    });
    try {
      final fresh = await widget.api.getTable(id: _localId(_base.id));
      if (!mounted || !widget.isCurrent()) return;
      setState(() {
        _base = fresh;
        _conflict = false;
        _failedKind = null;
        _failedServer = null;
        _refused = null;
        _name.text = switch (widget.mode) {
          _SchemaMode.renameTable => fresh.title,
          _SchemaMode.renameField =>
            fresh.fields
                    .where((field) => field.id == widget.field?.id)
                    .firstOrNull
                    ?.name ??
                _name.text,
          _SchemaMode.addField => '',
        };
      });
      widget.onRefreshed(fresh);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      setState(() {
        _failedKind = _TablesText.couldNotReloadTable;
        _failedServer = null;
      });
    } on Object {
      if (!mounted || !widget.isCurrent()) return;
      setState(() {
        _failedKind = _TablesText.couldNotReloadTable;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _reloading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final copy = widget.copy;
    final theme = Theme.of(context);
    final failed = _failureText(copy, _failedServer, _failedKind);
    final title = _schemaTitle(widget.mode, copy);
    final description = _schemaDescription(widget.mode, copy);
    final kinds = [
      (TableFieldKind.text, copy.kindText),
      (TableFieldKind.decimal, copy.kindDecimal),
      (TableFieldKind.date, copy.kindDate),
      (TableFieldKind.boolean, copy.kindBoolean),
    ];
    final enabled = !_busy && !_reloading;
    return Container(
      width: double.infinity,
      padding: EdgeInsets.all(tokens.space3),
      decoration: BoxDecoration(
        color: theme.colorScheme.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(tokens.radiusSm),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: theme.textTheme.titleSmall),
          SizedBox(height: tokens.space1),
          Text(description, style: theme.textTheme.bodySmall),
          SizedBox(height: tokens.space2),
          TextField(
            controller: _name,
            enabled: enabled,
            decoration: InputDecoration(
              labelText: widget.mode == _SchemaMode.renameTable
                  ? copy.tableName
                  : copy.columnName,
              errorText: _nameKind == null
                  ? _fieldErrorText(copy, _refused, '/name')
                  : _tablesText(copy, _nameKind!),
              errorMaxLines: 4,
            ),
            onChanged: (_) => setState(() {
              _refused = null;
              _nameKind = null;
            }),
            onSubmitted: (_) => unawaited(_save()),
          ),
          if (widget.mode == _SchemaMode.addField) ...[
            SizedBox(height: tokens.space2),
            Text(copy.type, style: theme.textTheme.labelLarge),
            SizedBox(height: tokens.space1),
            Wrap(
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                for (final (kind, label) in kinds)
                  ChoiceChip(
                    label: ChipLabel(label),
                    selected: _kind == kind,
                    onSelected: enabled
                        ? (_) => setState(() => _kind = kind)
                        : null,
                  ),
              ],
            ),
          ],
          if (failed != null) ...[
            SizedBox(height: tokens.space2),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(message: failed),
            ),
          ],
          SizedBox(height: tokens.space2),
          Wrap(
            spacing: tokens.space2,
            runSpacing: tokens.space2,
            children: [
              if (_conflict)
                FilledButton(
                  onPressed: _reloading ? null : () => unawaited(_reload()),
                  child: Text(copy.reloadLatest),
                )
              else
                FilledButton(
                  onPressed: enabled ? () => unawaited(_save()) : null,
                  child: Text(
                    widget.mode == _SchemaMode.addField ? copy.add : copy.save,
                  ),
                ),
              TextButton(
                onPressed: enabled ? widget.onClose : null,
                child: Text(copy.cancel),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _RowEditor extends StatefulWidget {
  const _RowEditor({
    required this.api,
    required this.client,
    required this.copy,
    required this.table,
    required this.row,
    required this.target,
    required this.isCurrent,
    required this.onClose,
    required this.onSaved,
    required this.onDeleted,
    required this.onRefreshed,
    required this.onLost,
    super.key,
  });

  final TablesApi api;
  final StubeClient client;
  final _TablesCopy copy;
  final HouseholdTable table;
  final TableRow? row;
  final _EditTarget target;
  final bool Function() isCurrent;
  final VoidCallback onClose;
  final ValueChanged<TableRow> onSaved;
  final ValueChanged<String> onDeleted;
  final ValueChanged<TableRow> onRefreshed;
  final void Function(StubeProblem) onLost;

  @override
  State<_RowEditor> createState() => _RowEditorState();
}

class _RowEditorState extends State<_RowEditor> {
  late TableRow? _base = widget.row;
  final _controllers = <String, TextEditingController>{};
  final _booleans = <String, bool?>{};
  late final _createDraft = widget.target.restore?.create ?? _DraftWrite();

  /// The answer that said the row of the open form was deleted meanwhile.
  StubeProblem? _goneProblem;
  bool get _gone => _goneProblem != null;
  bool _busy = false;
  bool _removing = false;
  bool _reloading = false;
  bool _conflict = false;
  bool _confirmingDelete = false;
  _TablesText? _failedKind;
  StubeProblem? _failedServer;
  StubeProblem? _refused;

  /// What is wrong with a typed value, by field, before anything is sent.
  Map<String, _TablesText> _mistyped = const {};

  bool get _editable => widget.table.role != TableRole.reader;

  @override
  void initState() {
    super.initState();
    _ensureFields();
    final left = widget.target.restore;
    if (left != null) _restore(left);
    widget.target.read = _draft;
  }

  void _restore(_RowDraft left) {
    left.texts.forEach((id, text) => _controllers[id]?.text = text);
    for (final MapEntry(:key, :value) in left.booleans.entries) {
      if (_booleans.containsKey(key)) _booleans[key] = value;
    }
    if (left.conflict) {
      _conflict = true;
      _failedKind = _TablesText.changedRow;
    }
    if (left.gone case final gone?) {
      _goneProblem = gone;
      _failedKind = null;
      _failedServer = gone;
    } else if (left.row case final row?) {
      unawaited(_checkStillThere(row));
    }
  }

  _RowDraft _draft() => (
    row: _base,
    texts: {
      for (final MapEntry(:key, :value) in _controllers.entries)
        key: value.text,
    },
    booleans: Map.of(_booleans),
    conflict: _conflict,
    gone: _goneProblem,
    create: _createDraft,
  );

  /// Says that [row] is gone. What is typed stays, and nothing read replaces it.
  Future<void> _checkStillThere(TableRow row) async {
    try {
      await widget.api.getTableRow(
        id: _localId(widget.table.id),
        row: _localId(row.id),
      );
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (e.status == 403) widget.onLost(e);
      if (e.status == 404) {
        await _rowNotFound(e, unknown: _TablesText.couldNotReloadRow);
      }
    } on Object {
      // Saving finds out.
    }
  }

  @override
  void didUpdateWidget(_RowEditor oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.table.id == widget.table.id) _ensureFields();
    for (final field in widget.table.fields) {
      final controller = _controllers[field.id];
      if (controller == null) continue;
      final text = widget.copy.retyped(
        field.kind,
        controller.text,
        oldWidget.copy,
      );
      if (text != controller.text) controller.text = text;
    }
  }

  void _ensureFields() {
    final ids = <String>{};
    for (final field in widget.table.fields) {
      ids.add(field.id);
      if (field.kind == TableFieldKind.boolean) {
        if (_booleans.containsKey(field.id)) continue;
        final cell = _base?.cells[field.id];
        _booleans[field.id] = cell is TableCellBoolean ? cell.value : null;
      } else if (!_controllers.containsKey(field.id)) {
        final cell = _base?.cells[field.id];
        _controllers[field.id] = TextEditingController(
          text: widget.copy.shown(field.kind, _cellText(cell)),
        );
      }
    }
    final removed = [
      for (final id in _controllers.keys)
        if (!ids.contains(id)) id,
    ];
    for (final id in removed) {
      _controllers.remove(id)?.dispose();
    }
    _booleans.removeWhere((id, _) => !ids.contains(id));
  }

  @override
  void dispose() {
    for (final controller in _controllers.values) {
      controller.dispose();
    }
    super.dispose();
  }

  bool get _changed {
    final base = _base;
    if (base == null) return true;
    for (final field in widget.table.fields) {
      if (field.kind == TableFieldKind.boolean) {
        final old = base.cells[field.id];
        final was = old is TableCellBoolean ? old.value : null;
        if (_booleans[field.id] != was) return true;
      } else {
        final text = _editableText(field);
        if (text != _textOf(field, base)) return true;
      }
    }
    return false;
  }

  ({String text, _TablesText? problem}) _typed(TableField field) {
    final raw = _controllers[field.id]?.text ?? '';
    return widget.copy.typed(
      field.kind,
      field.kind == TableFieldKind.text ? raw : raw.trim(),
    );
  }

  /// The text to store. One that cannot be read stays as it was typed.
  String _editableText(TableField field) => _typed(field).text;

  String _textOf(TableField field, TableRow? row) =>
      _cellText(row?.cells[field.id]);

  TableCell _textCellFor(TableField field) {
    final text = _editableText(field);
    return switch (field.kind) {
      TableFieldKind.decimal => TableCellDecimal(value: text),
      TableFieldKind.date => TableCellDate(value: text),
      TableFieldKind.text => TableCellText(value: text),
      TableFieldKind.boolean => throw StateError(
        'Boolean cells are chosen separately',
      ),
    };
  }

  Map<String, TableCell> _newCells() {
    final cells = <String, TableCell>{};
    for (final field in widget.table.fields) {
      if (field.kind == TableFieldKind.boolean) {
        final value = _booleans[field.id];
        if (value != null) cells[field.id] = TableCellBoolean(value: value);
        continue;
      }
      final text = _editableText(field);
      if (text.isEmpty) continue;
      cells[field.id] = _textCellFor(field);
    }
    return cells;
  }

  Map<String, TableCell?> _patchCells() {
    final base = _base;
    final cells = <String, TableCell?>{};
    if (base == null) return cells;
    for (final field in widget.table.fields) {
      if (field.kind == TableFieldKind.boolean) {
        final old = base.cells[field.id];
        final was = old is TableCellBoolean ? old.value : null;
        final now = _booleans[field.id];
        if (now != was) {
          cells[field.id] = now == null ? null : TableCellBoolean(value: now);
        }
        continue;
      }
      final text = _editableText(field);
      if (text == _textOf(field, base)) continue;
      cells[field.id] = text.isEmpty ? null : _textCellFor(field);
    }
    return cells;
  }

  Future<void> _save() async {
    if (_busy || _removing || _reloading || _conflict || _gone) return;
    final base = _base;
    if (base != null && !_changed) {
      widget.onClose();
      return;
    }
    final mistyped = {
      for (final field in widget.table.fields)
        if (field.kind != TableFieldKind.boolean)
          field.id: ?_typed(field).problem,
    };
    setState(() => _mistyped = mistyped);
    if (mistyped.isNotEmpty) return;
    NewTableRow? addBody;
    String? addKey;
    if (base == null) {
      final body = NewTableRow(cells: _newCells());
      addBody = body;
      addKey = _createDraft.keyFor(
        scope: 'add-row:${_localId(widget.table.id)}',
        body: body,
      );
      if (addKey == null) {
        setState(() {
          _refused = null;
          _failedKind = _TablesText.retryExpired;
          _failedServer = null;
        });
        return;
      }
    }
    setState(() {
      _busy = true;
      _failedKind = null;
      _failedServer = null;
      _refused = null;
    });
    try {
      final TableRow saved;
      if (base == null) {
        saved = await TablesApi(widget.client.forMutation(addKey!))
            .addTableRow(id: _localId(widget.table.id), body: addBody!);
      } else {
        saved = await widget.api.editTableRow(
          id: _localId(widget.table.id),
          row: _localId(base.id),
          ifMatch: '"${base.revision}"',
          body: TablePatch(cells: _patchCells()),
        );
      }
      if (!mounted || !widget.isCurrent()) return;
      widget.onSaved(saved);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      // Only the row may be gone, and then what is typed stays.
      if (e.status == 404 && base != null) {
        await _rowNotFound(e, unknown: _TablesText.couldNotSave);
        return;
      }
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      // Nothing said later takes back that the row is gone.
      if (_gone) return;
      if (e.status == 412) {
        setState(() {
          _conflict = true;
          _failedKind = _TablesText.changedRow;
          _failedServer = null;
        });
        return;
      }
      setState(() {
        _refused = e;
        _failedKind = null;
        _failedServer = e;
      });
    } on Object {
      if (!mounted || !widget.isCurrent() || _gone) return;
      setState(() {
        _failedKind = _TablesText.couldNotSave;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _busy = false);
    }
  }

  /// Reads the table once, to tell a deleted row from a table that is gone or no longer shared.
  /// [unknown] says what failed when the table cannot be read to tell.
  Future<void> _rowNotFound(
    StubeProblem gone, {
    required _TablesText unknown,
  }) async {
    try {
      await widget.api.getTable(id: _localId(widget.table.id));
    } on Object catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (e is StubeProblem && _isDenied(e)) {
        widget.onLost(e);
        return;
      }
      if (_gone) return;
      setState(() {
        _failedKind = unknown;
        _failedServer = null;
      });
      return;
    }
    if (!mounted || !widget.isCurrent() || _gone) return;
    setState(() {
      _goneProblem = gone;
      _confirmingDelete = false;
      _failedKind = null;
      _failedServer = gone;
      _refused = null;
    });
  }

  Future<void> _reload() async {
    final base = _base;
    if (base == null || _gone || _reloading || _busy || _removing) return;
    setState(() {
      _reloading = true;
      _failedKind = null;
      _failedServer = null;
      _refused = null;
    });
    try {
      final fresh = await widget.api.getTableRow(
        id: _localId(widget.table.id),
        row: _localId(base.id),
      );
      if (!mounted || !widget.isCurrent() || _gone) return;
      _ensureFields();
      setState(() {
        _base = fresh;
        for (final field in widget.table.fields) {
          if (field.kind == TableFieldKind.boolean) {
            final cell = fresh.cells[field.id];
            _booleans[field.id] = cell is TableCellBoolean ? cell.value : null;
          } else {
            final controller = _controllers[field.id] ??=
                TextEditingController();
            controller.text = widget.copy.shown(
              field.kind,
              _textOf(field, fresh),
            );
          }
        }
        _conflict = false;
        _failedKind = null;
        _failedServer = null;
        _refused = null;
        _mistyped = const {};
      });
      widget.onRefreshed(fresh);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (e.status == 404) {
        await _rowNotFound(e, unknown: _TablesText.couldNotReloadRow);
        return;
      }
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      if (_gone) return;
      setState(() {
        _failedKind = _TablesText.couldNotReloadRow;
        _failedServer = null;
      });
    } on Object {
      if (!mounted || !widget.isCurrent() || _gone) return;
      setState(() {
        _failedKind = _TablesText.couldNotReloadRow;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _reloading = false);
    }
  }

  Future<void> _delete() async {
    final base = _base;
    if (base == null ||
        _gone ||
        _busy ||
        _removing ||
        _reloading ||
        _conflict) {
      return;
    }
    setState(() {
      _removing = true;
      _failedKind = null;
      _failedServer = null;
      _refused = null;
      _confirmingDelete = false;
    });
    try {
      await widget.api.deleteTableRow(
        id: _localId(widget.table.id),
        row: _localId(base.id),
        ifMatch: '"${base.revision}"',
      );
      if (!mounted || !widget.isCurrent()) return;
      widget.onDeleted(base.id);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (e.status == 404) {
        await _rowNotFound(e, unknown: _TablesText.couldNotDelete);
        return;
      }
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      if (_gone) return;
      if (e.status == 412) {
        setState(() {
          _conflict = true;
          _failedKind = _TablesText.changedRow;
          _failedServer = null;
        });
        return;
      }
      setState(() {
        _failedKind = null;
        _failedServer = e;
      });
    } on Object {
      if (!mounted || !widget.isCurrent() || _gone) return;
      setState(() {
        _failedKind = _TablesText.couldNotDelete;
        _failedServer = null;
      });
    } finally {
      if (mounted && widget.isCurrent()) setState(() => _removing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final copy = widget.copy;
    final theme = Theme.of(context);
    final failed = _failureText(copy, _failedServer, _failedKind);
    final base = _base;
    final isNew = base == null;
    final active = !_busy && !_reloading && !_removing;
    final enabled = _editable && active;
    return Card(
      margin: EdgeInsets.zero,
      child: Padding(
        padding: EdgeInsets.all(tokens.space3),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              isNew ? copy.newRow : copy.rowDetails,
              style: theme.textTheme.titleMedium,
            ),
            SizedBox(height: tokens.space1),
            Text(
              !_editable
                  ? copy.readOnlyRowDescription
                  : isNew
                  ? copy.newRowDescription
                  : copy.editRowDescription,
              style: theme.textTheme.bodySmall,
            ),
            SizedBox(height: tokens.space3),
            if (_confirmingDelete)
              Text(
                copy.confirmDeleteRow,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: theme.colorScheme.error,
                ),
              )
            else
              for (final field in widget.table.fields) ...[
                if (field.kind == TableFieldKind.boolean)
                  Padding(
                    padding: EdgeInsets.only(bottom: tokens.space2),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(field.name, style: theme.textTheme.labelLarge),
                        SizedBox(height: tokens.space1),
                        Wrap(
                          spacing: tokens.space2,
                          runSpacing: tokens.space2,
                          children: [
                            for (final (value, label) in [
                              (null, copy.blank),
                              (true, copy.yes),
                              (false, copy.no),
                            ])
                              ChoiceChip(
                                label: ChipLabel(label),
                                selected: _booleans[field.id] == value,
                                onSelected: enabled
                                    ? (_) => setState(() {
                                        _booleans[field.id] = value;
                                        _refused = null;
                                      })
                                    : null,
                              ),
                          ],
                        ),
                      ],
                    ),
                  )
                else
                  Padding(
                    padding: EdgeInsets.only(bottom: tokens.space2),
                    child: TextField(
                      controller: _controllers[field.id],
                      enabled: enabled,
                      keyboardType: _keyboardFor(field.kind),
                      decoration: InputDecoration(
                        labelText: field.name,
                        errorText: switch (_mistyped[field.id]) {
                          final problem? => _tablesText(copy, problem),
                          null => _fieldErrorText(copy, _refused, field.id),
                        },
                        errorMaxLines: 4,
                      ),
                      onChanged: (_) => setState(() {
                        _refused = null;
                        _mistyped = {..._mistyped}..remove(field.id);
                      }),
                      onSubmitted: (_) => unawaited(_save()),
                    ),
                  ),
              ],
            if (failed != null) ...[
              SizedBox(height: tokens.space2),
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(message: failed),
              ),
            ],
            SizedBox(height: tokens.space3),
            Wrap(
              alignment: WrapAlignment.end,
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                if (_confirmingDelete) ...[
                  TextButton(
                    onPressed: _removing
                        ? null
                        : () => setState(() => _confirmingDelete = false),
                    child: Text(copy.keepRow),
                  ),
                  FilledButton(
                    onPressed: _removing ? null : () => unawaited(_delete()),
                    child: Text(copy.confirmDelete),
                  ),
                ] else ...[
                  TextButton(
                    onPressed: active ? widget.onClose : null,
                    child: Text(_editable ? copy.cancel : copy.close),
                  ),
                  if (!isNew && _editable && !_conflict && !_gone)
                    TextButton(
                      onPressed: enabled
                          ? () => setState(() => _confirmingDelete = true)
                          : null,
                      child: Text(copy.deleteRow),
                    ),
                  if (_conflict && !_gone)
                    FilledButton(
                      onPressed: _reloading ? null : () => unawaited(_reload()),
                      child: Text(copy.reloadLatest),
                    )
                  else if (_editable)
                    FilledButton(
                      onPressed: enabled && !_gone
                          ? () => unawaited(_save())
                          : null,
                      child: Text(isNew ? copy.addRow : copy.save),
                    ),
                ],
              ],
            ),
          ],
        ),
      ),
    );
  }
}
