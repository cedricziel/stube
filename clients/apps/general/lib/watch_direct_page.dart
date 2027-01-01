import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/devices_texts.dart';
import 'texts/hub_texts.dart';
import 'watch_direct.dart';

/// Lets the Watch read shared lists without the iPhone, or ends that.
class WatchDirectPage extends StatelessWidget {
  /// Creates the page for [watch].
  const WatchDirectPage({required this.watch, super.key});

  /// Bound to the account and the household.
  final WatchDirect watch;

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context).devices;
    return Scaffold(
      appBar: AppBar(
        title: StubeBarTitle(title: says.watchDirect, whole: true),
      ),
      body: ListenableBuilder(
        listenable: watch,
        builder: (context, _) => StubeActionPage(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Theme.of(context).extension<StubeTokens>()!.space4,
            children: <Widget>[
              Semantics(
                liveRegion: true,
                child: Text(
                  says.watchDirectMeaning(watch.status),
                  style: Theme.of(context).textTheme.bodyLarge,
                ),
              ),
              if (watch.failure case final failure?)
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(
                    message: says.watchDirectFailed(failure),
                  ),
                ),
              StubeMessageBlock.info(
                message: says.watchDirectEnds,
                plain: true,
              ),
            ],
          ),
          actions: [_action(says)],
        ),
      ),
    );
  }

  Widget _action(DevicesTexts says) => switch (watch.status) {
    WatchDirectStatus.on || WatchDirectStatus.ending => TextButton(
      onPressed: watch.status == WatchDirectStatus.on
          ? () => unawaited(watch.turnOff())
          : null,
      child: Text(says.turnOff),
    ),
    WatchDirectStatus.connecting => FilledButton(
      onPressed: null,
      child: Text(says.connecting),
    ),
    WatchDirectStatus.off || WatchDirectStatus.unknown => FilledButton(
      onPressed: () => unawaited(watch.turnOn()),
      child: Text(says.turnOn),
    ),
  };
}
