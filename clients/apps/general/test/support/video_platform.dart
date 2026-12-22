import 'dart:async';

import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter/widgets.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

/// A player that decodes nothing and records what it was asked to do.
class FakeVideoPlatform extends VideoPlayerPlatform {
  final sources = <DataSource>[];
  final seeks = <Duration>[];
  final disposed = <int>[];
  int plays = 0;
  int pauses = 0;

  /// Whether a new player never finishes loading.
  bool stalled = false;
  Duration position = Duration.zero;
  Duration length = const Duration(minutes: 10);
  final _events = <int, StreamController<VideoEvent>>{};

  int get alive => _events.length - disposed.length;

  void fail() => _events[sources.length]!.addError(
    PlatformException(code: 'VideoError', message: 'the next range failed'),
  );

  @override
  Future<void> init() async {}

  @override
  Future<int?> createWithOptions(VideoCreationOptions options) async {
    sources.add(options.dataSource);
    final id = sources.length;
    _events[id] = StreamController<VideoEvent>();
    if (stalled) return id;
    _events[id]!.add(
      VideoEvent(
        eventType: VideoEventType.initialized,
        size: const Size(160, 90),
        duration: length,
      ),
    );
    return id;
  }

  @override
  Stream<VideoEvent> videoEventsFor(int playerId) => _events[playerId]!.stream;

  @override
  Future<void> play(int playerId) async => plays++;

  @override
  Future<void> pause(int playerId) async => pauses++;

  @override
  Future<void> seekTo(int playerId, Duration position) async {
    seeks.add(position);
    this.position = position;
  }

  @override
  Future<Duration> getPosition(int playerId) async => position;

  @override
  Future<void> setLooping(int playerId, bool looping) async {}

  @override
  Future<void> setVolume(int playerId, double volume) async {}

  @override
  Future<void> setPlaybackSpeed(int playerId, double speed) async {}

  @override
  Future<void> setPreventsDisplaySleepDuringVideoPlayback(
    int playerId,
    bool preventsDisplaySleepDuringVideoPlayback,
  ) async {}

  @override
  Widget buildViewWithOptions(VideoViewOptions options) =>
      const SizedBox.expand();

  @override
  Future<void> dispose(int playerId) async => disposed.add(playerId);
}
