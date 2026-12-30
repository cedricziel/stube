part of 'tables.dart';

class _ExportPanel extends StatefulWidget {
  const _ExportPanel({
    required this.api,
    required this.copy,
    required this.table,
    required this.dialog,
    required this.isCurrent,
    required this.onLost,
    required this.onClose,
  });

  final TablesApi api;
  final _TablesCopy copy;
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
  String? _failed;
  String? _notice;
  int _run = 0;
  bool _disposed = false;
  void Function()? _cancelActive;

  bool _active(int run) =>
      !_disposed && mounted && run == _run && widget.isCurrent();

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _copy = _TablesCopy.of(StubeLanguageScope.of(context).tag);
  }

  @override
  void dispose() {
    _disposed = true;
    _run++;
    _cancelActive?.call();
    _cancelActive = null;
    super.dispose();
  }

  Future<void> _save() async {
    if (_busy || _disposed || !widget.isCurrent()) return;
    final dialog = widget.dialog;
    if (dialog == null) {
      setState(() => _failed = _copy.exportUnavailable);
      return;
    }
    final run = ++_run;
    setState(() {
      _busy = true;
      _failed = null;
      _notice = null;
    });
    Directory? scratch;
    IOSink? sink;
    StreamIterator<List<int>>? iterator;
    String? failure;
    StubeProblem? lost;
    String? notice;
    var saved = false;
    try {
      final stream = await widget.api.readTable(id: _localId(widget.table.id));
      if (!_active(run)) return;
      scratch = await dialog.createScratchDirectory();
      if (!_active(run)) return;
      final file = File(
        '${scratch.path}${Platform.pathSeparator}'
        '${_archiveName(widget.table.title)}',
      );
      sink = file.openWrite();
      final chunks = iterator = StreamIterator<List<int>>(stream);
      _cancelActive = () =>
          unawaited(chunks.cancel().catchError((Object _) {}));
      while (await chunks.moveNext()) {
        if (!_active(run)) return;
        sink.add(chunks.current);
        await sink.flush();
        if (!_active(run)) return;
      }
      iterator = null;
      _cancelActive = null;
      if (!_active(run)) return;
      await sink.close();
      sink = null;
      if (!_active(run)) return;
      if (await file.length() == 0) {
        throw const FormatException('empty export');
      }
      if (!_active(run)) return;
      saved = await dialog.save(sourcePath: file.path);
      if (!_active(run)) return;
      if (!saved) notice = _copy.saveCancelled;
    } on StubeProblem catch (e) {
      if (!_active(run)) return;
      if (_isDenied(e)) {
        lost = e;
      } else {
        failure = _problemText(e);
      }
    } on FormatException catch (_) {
      if (_active(run)) failure = _copy.exportEmpty;
    } on Object {
      if (_active(run)) failure = _copy.couldNotExport;
    } finally {
      _cancelActive = null;
      final openIterator = iterator;
      if (openIterator != null) {
        try {
          await openIterator.cancel();
        } on Object {
          // The read already failed; cleanup still removes the scratch.
        }
      }
      final openSink = sink;
      if (openSink != null) {
        try {
          await openSink.close();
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
        _failed = failure;
      });
      return;
    }
    if (saved) {
      widget.onClose();
      return;
    }
    setState(() {
      _busy = false;
      _notice = notice;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final copy = _copy;
    return AlertDialog(
      scrollable: true,
      title: Text(copy.exportTitle(widget.table.title)),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(copy.exportDescription, style: theme.textTheme.bodySmall),
          if (_failed != null) ...[
            SizedBox(height: tokens.space2),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(message: _failed!),
            ),
          ],
          if (_notice != null) ...[
            SizedBox(height: tokens.space2),
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.info(message: _notice!),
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
  final cut = clean.length > 120 ? clean.substring(0, 120).trim() : clean;
  final stem = cut.isEmpty || RegExp(r'^\.+$').hasMatch(cut) ? 'table' : cut;
  return '$stem.zip';
}
