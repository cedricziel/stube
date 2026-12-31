import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';
import 'share_review.dart';

/// What the person checks before a shared PDF is sent: the household and server it goes to, the
/// files, and the module that takes them (mobile-apps task 26.2d). Nothing is copied or uploaded
/// until they choose Send, and leaving the screen by any route cancels everything. Needs the Stube
/// theme above it.
class ShareReviewPage extends StatefulWidget {
  /// Shows [review] for the server at [serverHost]; the page loads it.
  const ShareReviewPage({
    required this.review,
    required this.serverHost,
    super.key,
  });

  /// The share under review, owned by this page: it is cancelled when the page goes.
  final ShareReview review;

  /// The signed-in server's host.
  final String serverHost;

  @override
  State<ShareReviewPage> createState() => _ShareReviewPageState();
}

class _ShareReviewPageState extends State<ShareReviewPage> {
  @override
  void initState() {
    super.initState();
    widget.review.addListener(_changed);
    unawaited(widget.review.load());
  }

  @override
  void dispose() {
    widget.review.removeListener(_changed);
    unawaited(widget.review.cancel());
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    if (widget.review.step == ShareReviewStep.done ||
        widget.review.step == ShareReviewStep.closed) {
      // The host shows the module; this screen only has to get out of the way.
      final navigator = Navigator.of(context);
      if (navigator.canPop()) navigator.pop();
      return;
    }
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context).transfers;
    final language = StubeLanguageScope.tagOf(context);
    final review = widget.review;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final step = review.step;
    final busy = step == ShareReviewStep.sending;
    final failed = switch (step) {
      ShareReviewStep.noTarget ||
      ShareReviewStep.notSupported ||
      ShareReviewStep.unavailable ||
      ShareReviewStep.stopped => review.message(says, language: language),
      _ => null,
    };
    return PopScope(
      // Leaving by any route ends the share at once, not when the page's exit animation does.
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) unawaited(review.cancel());
      },
      child: Scaffold(
        appBar: AppBar(title: Text(says.shareTitle)),
        body: step == ShareReviewStep.loading
            ? StubeLoading(label: HubTexts.of(context).loading)
            : StubeActionPage(
                body: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    if (review.files.isNotEmpty) ...<Widget>[
                      Text(
                        says.shareQuestion(
                          review.files.length,
                          review.householdName,
                          widget.serverHost,
                        ),
                        style: text.bodyLarge,
                      ),
                      SizedBox(height: tokens.space4),
                      for (final file in review.files)
                        ListTile(
                          contentPadding: EdgeInsets.zero,
                          leading: StubeIcon(_iconOf(file.type)),
                          title: Text(file.name),
                        ),
                    ],
                    if (review.targets.length > 1) ...<Widget>[
                      SizedBox(height: tokens.space4),
                      Text(says.shareTo, style: text.titleSmall),
                      for (final target in review.targets)
                        Semantics(
                          inMutuallyExclusiveGroup: true,
                          selected: review.selected == target,
                          child: ListTile(
                            contentPadding: EdgeInsets.zero,
                            leading: StubeIcon(
                              target.icon ?? StubeIcon.fallback,
                            ),
                            title: Text(target.nameFor(language)),
                            trailing: review.selected == target
                                ? StubeIcon('check', semanticLabel: says.chosen)
                                : null,
                            selected: review.selected == target,
                            enabled: !busy,
                            onTap: () => review.choose(target),
                          ),
                        ),
                    ] else if (review.selected != null) ...<Widget>[
                      SizedBox(height: tokens.space4),
                      Text(
                        says.shareGoesTo(review.selected!.nameFor(language)),
                        style: text.bodyMedium,
                      ),
                    ],
                    if (busy) ...<Widget>[
                      SizedBox(height: tokens.space4),
                      LinearProgressIndicator(semanticsLabel: says.uploading),
                    ],
                    if (failed != null) ...<Widget>[
                      SizedBox(height: tokens.space4),
                      StubeMessageBlock.error(message: failed),
                    ],
                  ],
                ),
                actions: <Widget>[
                  if (review.targets.isNotEmpty)
                    FilledButton(
                      onPressed: review.canSend
                          ? () => unawaited(review.send())
                          : null,
                      child: Text(busy ? says.sending : says.send),
                    ),
                  TextButton(
                    onPressed: () => unawaited(review.cancel()),
                    child: Text(
                      step == ShareReviewStep.noTarget ||
                              step == ShareReviewStep.notSupported ||
                              step == ShareReviewStep.unavailable
                          ? says.close
                          : says.cancel,
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}

/// The icon Files shows for a file of [type].
String _iconOf(String type) => switch (type.split('/').first) {
  'image' => 'photos',
  'audio' => 'music',
  'video' => 'video',
  'text' => 'file-text',
  _ when type == 'application/pdf' => 'file-pdf',
  _ => 'file',
};
