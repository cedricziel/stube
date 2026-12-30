import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_send_copy.dart';
import 'texts/share_several_words.dart';

/// The reason shown beside a disabled Share when too many are chosen.
const photosShareTooMany = 'Choose $photosShareMaxItems or fewer to share.';

/// Asks how to share the chosen photos, fetches them with progress and opens the share sheet.
class PhotosShareSeveralPanel extends StatefulWidget {
  /// Creates the panel for [items].
  const PhotosShareSeveralPanel({
    required this.items,
    required this.service,
    required this.client,
    required this.isCurrent,
    required this.close,
    super.key,
  });

  /// What was chosen, at most [photosShareMaxItems].
  final List<PhotosSendItem> items;

  /// Fetches the copies and opens the sheet.
  final PhotosSendCopyService service;

  /// Client bound to this view and session.
  final OwnerAlbumContentsClient client;

  /// Whether the account and view are still active.
  final bool Function() isCurrent;

  /// Returns to the photos. `keep` holds the ids to leave chosen: all of them when nothing
  /// was sent, those that failed after a share of the others, none once all were shared.
  final void Function(List<String> keep) close;

  @override
  State<PhotosShareSeveralPanel> createState() =>
      _PhotosShareSeveralPanelState();
}

class _PhotosShareSeveralPanelState extends State<PhotosShareSeveralPanel> {
  var _preview = false;
  var _removeMetadata = false;

  /// The run in progress; null while the question or an answer shows.
  ThumbnailTransfer? _transfer;
  var _done = 0;

  /// How many are ready and the answer wanted, when not all are.
  ({int ready, Completer<bool> answer})? _partial;
  PhotosSendSeveralResult? _result;
  final _confirm = GlobalKey();

  /// The sheet this is in, which stays on screen for a moment after it is dismissed.
  ModalRoute<void>? _route;
  bool get _leaving => !(_route?.isActive ?? true);

  int get _total => widget.items.length;
  bool get _video => widget.items.any((item) => item.video);
  List<String> get _ids => [for (final item in widget.items) item.assetId];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void dispose() {
    _transfer?.cancel();
    super.dispose();
  }

  Future<void> _share() async {
    if (_transfer != null || _leaving || !widget.isCurrent()) return;
    final box = _confirm.currentContext?.findRenderObject() as RenderBox?;
    final origin = box == null
        ? null
        : box.localToGlobal(Offset.zero) & box.size;
    final transfer = ThumbnailTransfer();
    bool active() => mounted && !_leaving && identical(transfer, _transfer);
    setState(() {
      _transfer = transfer;
      _done = 0;
      _result = null;
    });
    final result = await widget.service.sendSeveral(
      client: widget.client,
      items: widget.items,
      transfer: transfer,
      isCurrent: () => mounted && !_leaving && widget.isCurrent(),
      origin: origin,
      preview: _preview,
      removeMetadata: !_preview && _removeMetadata,
      onProgress: (done, _) {
        if (active()) setState(() => _done = done);
      },
      onPartial: (ready, _) {
        final answer = Completer<bool>();
        if (!active()) return Future.value(false);
        setState(() => _partial = (ready: ready, answer: answer));
        return answer.future;
      },
    );
    if (!active()) return;
    final shared = result.status == PhotosSendCopyStatus.shared;
    if (result.status == PhotosSendCopyStatus.dismissed ||
        (shared && result.failed.isEmpty)) {
      widget.close(shared ? const [] : _ids);
      return;
    }
    setState(() {
      _transfer = null;
      _partial = null;
      _result = result;
    });
  }

  void _answer({required bool share}) {
    final partial = _partial;
    if (partial == null || partial.answer.isCompleted) return;
    setState(() => _partial = null);
    partial.answer.complete(share);
  }

  void _close() {
    if (_leaving) return;
    _transfer?.cancel();
    final result = _result;
    widget.close(
      result?.status == PhotosSendCopyStatus.shared ? result!.failed : _ids,
    );
  }

  void _sharePreviews() {
    setState(() {
      _preview = true;
      _result = null;
    });
    unawaited(_share());
  }

  String _words(ShareSeveralWords says, PhotosSendSeveralResult result) {
    final failed = result.failed.length;
    return switch (result.status) {
      PhotosSendCopyStatus.shared => says.sharedSome(_total - failed, _total),
      PhotosSendCopyStatus.tooLarge => says.tooLarge(previews: _preview),
      PhotosSendCopyStatus.metadataNotRemoved => says.notCleaned(
        failed,
        _total,
      ),
      PhotosSendCopyStatus.unconfirmed => says.unconfirmed,
      PhotosSendCopyStatus.signInRequired => says.signInAgain,
      PhotosSendCopyStatus.unavailable => says.unavailable,
      _ => says.failed,
    };
  }

  // The sheet is over a page that may still be in English; it is a page of its own.
  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _sheet));

  Widget _sheet(BuildContext context) {
    final says = ShareSeveralWords.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final result = _result;
    final Widget content;
    final List<Widget> buttons;
    if (_partial case (:final ready, answer: _)) {
      content = Semantics(
        liveRegion: true,
        child: Text(says.someReady(ready, _total)),
      );
      buttons = [
        TextButton(onPressed: _close, child: Text(says.cancel)),
        FilledButton(
          onPressed: () => _answer(share: true),
          child: Text(says.shareReady(ready)),
        ),
      ];
    } else if (_transfer != null) {
      final words = _done < _total
          ? says.preparing(_done + 1, _total)
          : says.opening;
      content = Column(
        mainAxisSize: MainAxisSize.min,
        spacing: tokens.space2,
        children: [
          LinearProgressIndicator(value: _done / _total),
          Semantics(liveRegion: true, child: Text(words)),
        ],
      );
      buttons = [TextButton(onPressed: _close, child: Text(says.cancel))];
    } else if (result != null) {
      final previews =
          !_preview &&
          (result.status == PhotosSendCopyStatus.metadataNotRemoved ||
              result.status == PhotosSendCopyStatus.tooLarge);
      content = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: tokens.space2,
        children: [
          Semantics(liveRegion: true, child: Text(_words(says, result))),
          if (previews && _video) Text(says.videosNote),
        ],
      );
      buttons = [
        TextButton(onPressed: _close, child: Text(says.back)),
        if (previews)
          FilledButton(
            onPressed: _sharePreviews,
            child: Text(says.sharePreviews),
          ),
      ];
    } else {
      content = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: tokens.space3,
        children: [
          SegmentedButton<bool>(
            segments: [
              ButtonSegment(value: false, label: Text(says.original)),
              ButtonSegment(value: true, label: Text(says.preview)),
            ],
            selected: {_preview},
            onSelectionChanged: (choice) =>
                setState(() => _preview = choice.single),
          ),
          StubeMessageBlock.info(
            message: _preview
                ? says.previewNote
                : _removeMetadata
                ? says.cleanedNote
                : says.originalNote,
          ),
          if (_preview && _video) Text(says.videosNote),
          if (!_preview)
            StubeSwitchTile(
              title: says.removeMetadata,
              value: _removeMetadata,
              onChanged: (value) => setState(() => _removeMetadata = value),
            ),
          if (!_preview && _removeMetadata) Text(says.removeMetadataNote),
        ],
      );
      buttons = [
        TextButton(onPressed: _close, child: Text(says.cancel)),
        FilledButton(
          key: _confirm,
          autofocus: true,
          onPressed: () => unawaited(_share()),
          child: Text(says.chooseWhere),
        ),
      ];
    }
    // In a sheet: a tap beside it or a system Back is Cancel.
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _close();
      },
      child: StubeSheet(
        title: says.title(_total, video: _video),
        children: [
          Flexible(
            child: SingleChildScrollView(
              padding: EdgeInsets.symmetric(
                horizontal: tokens.space4,
                vertical: tokens.space2,
              ),
              child: content,
            ),
          ),
          // Below what scrolls, so they stay in reach at large text.
          Padding(
            padding: EdgeInsets.symmetric(
              horizontal: tokens.space4,
              vertical: tokens.space2,
            ),
            child: Wrap(
              alignment: WrapAlignment.end,
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: buttons,
            ),
          ),
        ],
      ),
    );
  }
}
