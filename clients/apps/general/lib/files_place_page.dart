import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'files_place.dart';
import 'texts/devices_texts.dart';
import 'texts/hub_texts.dart';

/// Shows Stube in the Files app or Finder, or takes it out.
class FilesPlacePage extends StatelessWidget {
  /// Creates the page for [place].
  const FilesPlacePage({required this.place, super.key});

  /// Bound to the account and the household.
  final FilesPlace place;

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.of(context).devices;
    final finder = place.inFinder;
    return Scaffold(
      appBar: AppBar(
        title: StubeBarTitle(
          title: says.filesPlace(finder: finder),
          whole: true,
        ),
      ),
      body: ListenableBuilder(
        listenable: place,
        builder: (context, _) => StubeActionPage(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Theme.of(context).extension<StubeTokens>()!.space4,
            children: <Widget>[
              Semantics(
                liveRegion: true,
                child: Text(
                  says.filesPlaceMeaning(place.status, finder: finder),
                  style: Theme.of(context).textTheme.bodyLarge,
                ),
              ),
              if (place.failure case final failure?)
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(
                    message: says.filesPlaceFailed(failure, finder: finder),
                  ),
                ),
              if (place.kept.isNotEmpty)
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.info(
                    message: says.filesPlaceKept(place.kept),
                  ),
                ),
              if (place.status != FilesPlaceStatus.ended)
                StubeMessageBlock.info(
                  message: says.filesPlaceEnds,
                  plain: true,
                ),
            ],
          ),
          actions: [
            ..._actions(says),
            if (place.kept.isNotEmpty) ...[
              TextButton(
                onPressed: () => unawaited(place.showKept()),
                child: Text(says.showFolder),
              ),
              TextButton(
                onPressed: () => unawaited(place.forgetKept()),
                child: Text(says.done),
              ),
            ],
          ],
        ),
      ),
    );
  }

  List<Widget> _actions(DevicesTexts says) => switch (place.status) {
    FilesPlaceStatus.on || FilesPlaceStatus.disabled => [
      TextButton(
        onPressed: () => unawaited(place.turnOff()),
        child: Text(says.turnOff),
      ),
    ],
    FilesPlaceStatus.busy => [
      FilledButton(onPressed: null, child: Text(says.connecting)),
    ],
    final status => [
      FilledButton(
        onPressed: () => unawaited(place.turnOn()),
        child: Text(
          status == FilesPlaceStatus.ended ? says.signInAgain : says.turnOn,
        ),
      ),
      if (status == FilesPlaceStatus.ended)
        TextButton(
          onPressed: () => unawaited(place.turnOff()),
          child: Text(says.turnOff),
        ),
    ],
  };
}
