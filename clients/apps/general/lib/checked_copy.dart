import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';
import 'texts/transfers_texts.dart';

const _disk = MethodChannel('dev.stube.general/checked');

/// One account route, with at most one network operation in flight.
final class CheckedCopyLifetime {
  Completer<void>? _pending;
  bool _stopped = false;

  /// A retired route can never resume, even after a failed account switch.
  bool get stopped => _stopped;

  /// Wake the traversal so its own finally blocks release the native stack.
  void stop() {
    if (_stopped) return;
    _stopped = true;
    _pending?.complete();
  }

  Completer<void> _begin() {
    if (_stopped) throw StateError('Stopped');
    return _pending = Completer<void>();
  }

  Future<List<FilesNode>> _listing(
    Future<List<FilesNode>> Function(Future<void>) read,
  ) async {
    final abort = _begin();
    try {
      return await Future.any([
        read(abort.future),
        abort.future.then<List<FilesNode>>((_) => throw StateError('Stopped')),
      ]);
    } finally {
      _pending = null;
    }
  }

  Future<List<FilesNode>> _folders(DesktopFolder source) =>
      _listing((abort) => source.folders(abortTrigger: abort));
}

/// Copy only while the account route that opened the picker remains current. The report is worded
/// by [says].
Future<String> checkedCopy(
  DesktopFolder source,
  FilesNode folder,
  bool Function() active,
  CheckedCopyLifetime lifetime, {
  TransfersTexts says = const EnglishTransfersTexts(),
}) async {
  void check() {
    if (lifetime.stopped || !active()) throw StateError('Stopped');
  }

  Future<T?> disk<T>(String method, [Object? value]) {
    check();
    return _disk.invokeMethod<T>(method, value);
  }

  var verified = 0;
  final warnings = <String>[];
  final visited = {folder.id};

  Future<void> save(FilesNode item, String path) async {
    await disk<void>('create', item.name);
    try {
      check();
      final abort = lifetime._begin();
      final chunks = StreamIterator(
        source.original(item, abortTrigger: abort.future),
      );
      // Cancel wakes moveNext even if the socket never closes. An append
      // already on the native channel still finishes before close.
      abort.future.then((_) => chunks.cancel()).ignore();
      try {
        while (await chunks.moveNext()) {
          await disk<void>('append', Uint8List.fromList(chunks.current));
        }
      } finally {
        lifetime._pending = null;
        chunks.cancel().ignore();
      }
      await disk<void>('reopen');
      final hash = Blake3Hasher();
      while (true) {
        final bytes = await disk<Uint8List>('read');
        if (bytes == null) break;
        hash.update(bytes);
      }
      if (hash.finalizeHex() == item.blake3) {
        verified++;
      } else {
        warnings.add(says.copyMismatch(path));
      }
    } finally {
      await _disk.invokeMethod<void>('close');
    }
  }

  Future<List<FilesNode>> listing(String id) =>
      lifetime._listing((abort) => source.contents(id, abortTrigger: abort));

  Future<void> visit(FilesNode parent, String prefix) async {
    final items = await listing(parent.id);
    for (final item in items) {
      check();
      final path = '$prefix${item.name}';
      if (!safeName(item.name, allowHidden: true)) {
        warnings.add(says.copyUnsafeName(prefix));
        continue;
      }
      if (!item.managed ||
          !visited.add(item.id) ||
          (item.kind == 'file' && item.blake3 == null)) {
        warnings.add(says.copySkipped(path));
        continue;
      }
      try {
        if (item.kind == 'folder') {
          await disk<void>('enter', item.name);
          try {
            await visit(item, '$path/');
          } finally {
            await _disk.invokeMethod<void>('leave');
          }
        } else {
          await save(item, path);
        }
      } on Exception {
        check();
        warnings.add(says.copyFailed(path));
      }
    }
    check();
    final after = await listing(parent.id);
    Object signature(FilesNode n) =>
        (n.id, n.name, n.managed, n.blake3, n.contentVersion);
    if (!listEquals(
      items.map(signature).toList(),
      after.map(signature).toList(),
    )) {
      warnings.add(says.copyChanged(prefix));
    }
  }

  final name = await disk<String>('choose', says.copyHere);
  if (name == null) return says.copyNone;
  try {
    check();
    if (!(await lifetime._folders(source))
        .any((n) => n.id == folder.id && n.name == folder.name)) {
      throw const FormatException();
    }
    await visit(folder, '${folder.name}/');
  } on Exception {
    warnings.add(says.copyUnchecked(folder.name));
  } finally {
    await _disk.invokeMethod<void>('finish');
  }
  check();
  return [
    says.copyVerified(name, verified),
    if (warnings.isNotEmpty) says.copyIncomplete,
    ...warnings,
  ].join('\n');
}

/// A one-time export scoped to this Settings route.
class CheckedCopyPage extends StatefulWidget {
  /// Use the signed-in member's Files client.
  const CheckedCopyPage({
    required this.source,
    required this.active,
    required this.lifetime,
    super.key,
  });

  /// Bound to the current account and household.
  final DesktopFolder source;

  /// Whether this route can still access that household.
  final bool Function() active;

  /// Ends when the account changes or the route closes.
  final CheckedCopyLifetime lifetime;

  @override
  State<CheckedCopyPage> createState() => _CheckedCopyPageState();
}

class _CheckedCopyPageState extends State<CheckedCopyPage> {
  late final _folders = widget.lifetime._folders(widget.source);

  @override
  void dispose() {
    widget.lifetime.stop();
    super.dispose();
  }

  String? _report;
  bool _busy = false;
  TransfersTexts get _says => HubTexts.of(context).transfers;
  bool _active() => mounted && !widget.lifetime.stopped && widget.active();

  Future<void> _copy(FilesNode folder) async {
    if (_busy || !_active()) return;
    final says = _says;
    setState(() => _busy = true);
    try {
      _report = await checkedCopy(
        widget.source,
        folder,
        _active,
        widget.lifetime,
        says: says,
      );
    } on Object {
      _report = says.copyInterrupted;
    }
    if (_active()) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(HubTexts.of(context).checkedCopy)),
    body: FutureBuilder(
      future: _folders,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return Center(child: Text(_says.copyNotLoaded));
        }
        final folders = snapshot.data;
        if (folders == null) return StubeLoading(label: _says.copyLoading);
        if (folders.isEmpty) {
          return Center(child: Text(_says.copyNoFolders));
        }
        if (_busy) {
          return StubeLoading(label: _says.copying);
        }
        return ListView(
          padding: EdgeInsets.all(
            Theme.of(context).extension<StubeTokens>()!.space6,
          ),
          children: [
            if (_report case final report?)
              Semantics(liveRegion: true, child: SelectableText(report)),
            Text(_says.copyHow),
            for (final folder in folders)
              StubeValueTile(
                title: folder.name,
                value: _says.copyChoose,
                onTap: () => _copy(folder),
              ),
          ],
        );
      },
    ),
  );
}
