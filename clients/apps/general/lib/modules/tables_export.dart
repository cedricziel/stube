part of 'tables.dart';

const _exportWriteBlock = 64 * 1024;

enum _ExportFailure { unavailable, problem, empty, couldNotExport }

class _ExportControl {
  _ExportPanelState? _panel;

  void _attach(_ExportPanelState panel) => _panel = panel;

  void _detach(_ExportPanelState panel) {
    if (identical(_panel, panel)) _panel = null;
  }

  void cancel() => _panel?._abort();
}

class _ExportPanel extends StatefulWidget {
  const _ExportPanel({
    required this.client,
    required this.copy,
    required this.control,
    required this.table,
    required this.dialog,
    required this.isCurrent,
    required this.onLost,
    required this.onClose,
  });

  final StubeClient client;
  final _TablesCopy copy;
  final _ExportControl control;
  final HouseholdTable table;
  final host.SaveDialog? dialog;
  final bool Function() isCurrent;
  final void Function(StubeProblem) onLost;
  final VoidCallback onClose;

  @override
  State<_ExportPanel> createState() => _ExportPanelState();
}

class _ExportPanelState extends State<_ExportPanel> {
  late _TablesCopy _copy = widget.copy;
  bool _busy = false;
  _ExportFailure? _failure;
  StubeProblem? _failureProblem;
  bool _cancelled = false;
  int _run = 0;
  bool _disposed = false;
  void Function()? _cancelActive;

  bool _active(int run) =>
      !_disposed && mounted && run == _run && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    widget.control._attach(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _copy = _TablesCopy.of(StubeLanguageScope.of(context).tag);
  }

  void _abort() {
    _run++;
    final cancel = _cancelActive;
    _cancelActive = null;
    cancel?.call();
  }

  @override
  void dispose() {
    _disposed = true;
    widget.control._detach(this);
    _abort();
    super.dispose();
  }

  Future<void> _save() async {
    if (_busy || _disposed || !widget.isCurrent()) return;
    final dialog = widget.dialog;
    if (dialog == null) {
      setState(() {
        _failure = _ExportFailure.unavailable;
        _failureProblem = null;
        _cancelled = false;
      });
      return;
    }
    final run = ++_run;
    setState(() {
      _busy = true;
      _failure = null;
      _failureProblem = null;
      _cancelled = false;
    });
    Directory? scratch;
    RandomAccessFile? handle;
    StreamIterator<List<int>>? chunks;
    Future<bool>? pending;
    Future<void>? stopping;
    Future<void> stopRead() {
      final already = stopping;
      if (already != null) return already;
      final iterator = chunks;
      if (iterator == null) return Future<void>.value();
      chunks = null;
      return stopping = () async {
        try {
          await iterator.cancel();
        } on Object {
          // The read already failed; cleanup still removes the scratch.
        }
        final wait = pending;
        pending = null;
        if (wait != null) {
          try {
            await wait;
          } on Object {
            // A late read error after the export stopped is expected.
          }
        }
      }();
    }

    final abort = Completer<void>();
    void cancelActive() {
      if (!abort.isCompleted) abort.complete();
      unawaited(stopRead());
    }

    _ExportFailure? failure;
    StubeProblem? failureProblem;
    StubeProblem? lost;
    var cancelled = false;
    var saved = false;
    try {
      _cancelActive = cancelActive;
      final stream = await TablesApi(
        widget.client.withAbortTrigger(abort.future),
      ).readTable(id: _localId(widget.table.id));
      chunks = StreamIterator<List<int>>(stream);
      pending = chunks!.moveNext();
      unawaited(
        pending!.then<void>((_) {}, onError: (Object _, StackTrace _) {}),
      );
      if (!_active(run)) return;
      scratch = await dialog.createScratchDirectory();
      if (!_active(run)) return;
      final file = File(
        '${scratch.path}${Platform.pathSeparator}'
        '${_archiveName(widget.table.title)}',
      );
      handle = await file.open(mode: FileMode.write);
      if (!_active(run)) return;
      var more = await pending!;
      pending = null;
      while (more) {
        if (!_active(run)) return;
        final chunk = chunks!.current;
        for (
          var offset = 0;
          offset < chunk.length;
          offset += _exportWriteBlock
        ) {
          if (!_active(run)) return;
          final end = offset + _exportWriteBlock < chunk.length
              ? offset + _exportWriteBlock
              : chunk.length;
          await handle.writeFrom(chunk, offset, end);
        }
        if (!_active(run)) return;
        pending = chunks!.moveNext();
        unawaited(
          pending!.then<void>((_) {}, onError: (Object _, StackTrace _) {}),
        );
        more = await pending!;
        pending = null;
      }
      chunks = null;
      if (!_active(run)) return;
      await handle.flush();
      await handle.close();
      handle = null;
      if (!_active(run)) return;
      if (await file.length() == 0) {
        throw const FormatException('empty export');
      }
      if (!_active(run)) return;
      saved = await dialog.save(sourcePath: file.path);
      if (!_active(run)) return;
      if (!saved) cancelled = true;
    } on StubeProblem catch (e) {
      if (!_active(run)) return;
      if (_isDenied(e)) {
        lost = e;
      } else {
        failure = _ExportFailure.problem;
        failureProblem = e;
      }
    } on FormatException catch (_) {
      if (_active(run)) failure = _ExportFailure.empty;
    } on Object {
      if (_active(run)) failure = _ExportFailure.couldNotExport;
    } finally {
      _cancelActive = null;
      await stopRead();
      final openHandle = handle;
      if (openHandle != null) {
        try {
          await openHandle.close();
        } on Object {
          // The write already failed; cleanup still removes the scratch.
        }
      }
      final dir = scratch;
      if (dir != null) {
        try {
          dir.deleteSync(recursive: true);
        } on FileSystemException {
          // The system can evict the cache independently of the picker.
        }
      }
    }
    if (!_active(run)) return;
    if (lost != null) {
      widget.onLost(lost);
      return;
    }
    if (failure != null) {
      setState(() {
        _busy = false;
        _failure = failure;
        _failureProblem = failureProblem;
      });
      return;
    }
    if (saved) {
      widget.onClose();
      return;
    }
    setState(() {
      _busy = false;
      _cancelled = cancelled;
    });
  }

  String? _failureText(_TablesCopy copy) {
    final failure = _failure;
    if (failure == null) return null;
    return switch (failure) {
      _ExportFailure.unavailable => copy.exportUnavailable,
      _ExportFailure.problem =>
        _problemText(_failureProblem!) ?? copy.couldNotExport,
      _ExportFailure.empty => copy.exportEmpty,
      _ExportFailure.couldNotExport => copy.couldNotExport,
    };
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final copy = _copy;
    final failed = _failureText(copy);
    final notice = _cancelled ? copy.saveCancelled : null;
    return AlertDialog(
      scrollable: true,
      title: _DialogTitle(copy.exportTitle(widget.table.title)),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(copy.exportDescription, style: theme.textTheme.bodySmall),
          if (failed != null) ...[
            SizedBox(height: tokens.space2),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(message: failed),
            ),
          ],
          if (notice != null) ...[
            SizedBox(height: tokens.space2),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.info(message: notice),
            ),
          ],
        ],
      ),
      actions: [
        TextButton(onPressed: widget.onClose, child: Text(copy.cancel)),
        FilledButton(
          onPressed: _busy ? null : () => unawaited(_save()),
          child: Text(copy.export),
        ),
      ],
    );
  }
}

String _archiveName(String title) {
  final clean = title
      .replaceAll(RegExp(r'[/\\\u0000-\u001f\u007f]'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim()
      .replaceFirst(RegExp(r'^[.\s]+'), '')
      .trim();
  const suffix = '.zip';
  const maxStemBytes = 255 - 4;
  final runes = clean.runes.toList();
  final limited = runes.length > 120 ? runes.take(120) : runes;
  var bytes = 0;
  final kept = <int>[];
  for (final rune in limited) {
    final size = utf8.encode(String.fromCharCode(rune)).length;
    if (bytes + size > maxStemBytes) break;
    kept.add(rune);
    bytes += size;
  }
  final cut = String.fromCharCodes(kept).trim();
  final stem = cut.isEmpty || RegExp(r'^\.+$').hasMatch(cut) ? 'table' : cut;
  return '$stem$suffix';
}
