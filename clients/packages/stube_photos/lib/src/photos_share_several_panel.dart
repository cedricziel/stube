import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_add.dart';
import 'photos_send_copy.dart';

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

  String _words(PhotosSendSeveralResult result) {
    final failed = result.failed.length;
    return switch (result.status) {
      PhotosSendCopyStatus.shared =>
        'Shared ${_total - failed} of $_total. The other $failed could not '
            'be fetched and stay selected.',
      PhotosSendCopyStatus.tooLarge =>
        _preview ? 'Too large to share at once. Choose fewer videos.' : 'Too large to share at once. Choose fewer items or share previews.',
      PhotosSendCopyStatus.metadataNotRemoved =>
        '$failed of $_total could not be cleaned of metadata. Nothing was '
            'shared.',
      PhotosSendCopyStatus.unconfirmed =>
        'Your device did not say whether they were sent.',
      PhotosSendCopyStatus.signInRequired =>
        'Sign in again to share. Nothing was shared.',
      PhotosSendCopyStatus.unavailable =>
        'These are not available right now. Nothing was shared.',
      _ => 'They could not be prepared. Nothing was shared. Try again.',
    };
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final items = albumItemWords(_total, video: _video);
    final result = _result;
    const videos =
        'Videos are sent as originals and can include location data.';
    final Widget content;
    final List<Widget> buttons;
    if (_partial case (:final ready, answer: _)) {
      content = Semantics(
        liveRegion: true,
        child: Text('$ready of $_total are ready. Share those?'),
      );
      buttons = [
        TextButton(onPressed: _close, child: const Text('Cancel')),
        FilledButton(
          onPressed: () => _answer(share: true),
          child: Text('Share $ready'),
        ),
      ];
    } else if (_transfer != null) {
      final words = _done < _total
          ? 'Preparing ${_done + 1} of $_total'
          : 'Opening the share sheet';
      content = Column(
        mainAxisSize: MainAxisSize.min,
        spacing: tokens.space2,
        children: [
          LinearProgressIndicator(value: _done / _total),
          Semantics(liveRegion: true, child: Text(words)),
        ],
      );
      buttons = [TextButton(onPressed: _close, child: const Text('Cancel'))];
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
          Semantics(liveRegion: true, child: Text(_words(result))),
          if (previews && _video) const Text(videos),
        ],
      );
      buttons = [
        TextButton(onPressed: _close, child: const Text('Back')),
        if (previews)
          FilledButton(
            onPressed: _sharePreviews,
            child: const Text('Share previews instead'),
          ),
      ];
    } else {
      content = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: tokens.space3,
        children: [
          SegmentedButton<bool>(
            segments: const [
              ButtonSegment(value: false, label: Text('Original')),
              ButtonSegment(value: true, label: Text('Preview')),
            ],
            selected: {_preview},
            onSelectionChanged: (choice) =>
                setState(() => _preview = choice.single),
          ),
          StubeMessageBlock.info(
            message: _preview
                ? 'Smaller copies of the photos go to the app you choose, '
                      'without location or camera data.'
                : _removeMetadata
                ? 'Copies without location or camera data go to the app you '
                      'choose.'
                : 'The original files go to the app you choose, unchanged. '
                      'They can include location data.',
          ),
          if (_preview && _video) const Text(videos),
          if (!_preview)
            StubeSwitchTile(
              title: 'Remove metadata (JPEG only)',
              value: _removeMetadata,
              onChanged: (value) => setState(() => _removeMetadata = value),
            ),
          if (!_preview && _removeMetadata)
            const Text(
              'This works for JPEG photos only. If any chosen one cannot be '
              'cleaned, nothing is shared.',
            ),
        ],
      );
      buttons = [
        TextButton(onPressed: _close, child: const Text('Cancel')),
        FilledButton(
          key: _confirm,
          autofocus: true,
          onPressed: () => unawaited(_share()),
          child: const Text('Choose where to send'),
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
        title: 'Share $items',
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
