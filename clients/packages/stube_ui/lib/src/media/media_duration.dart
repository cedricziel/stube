/// A video's length in whole seconds, or null when no length should be shown.
///
/// A missing, zero or negative duration has none. Any other duration rounds to the nearest
/// second, with one second as the least, so a positive length never reads as 0:00.
int? _wholeSeconds(Duration? duration) {
  if (duration == null || duration <= Duration.zero) return null;
  final rounded = (duration.inMilliseconds + 500) ~/ 1000;
  return rounded < 1 ? 1 : rounded;
}

/// The length of a video as a tile shows it: `m:ss`, or `h:mm:ss` from one hour.
///
/// Returns null when [duration] is null, zero or negative: nothing is invented or defaulted.
/// The value rounds to the nearest second with 0:01 as the least, so 59.6 seconds is `1:00` and
/// exactly one hour is `1:00:00`.
String? formatMediaDuration(Duration? duration) {
  final total = _wholeSeconds(duration);
  if (total == null) return null;
  final hours = total ~/ 3600;
  final minutes = total % 3600 ~/ 60;
  final seconds = total % 60;
  final ss = seconds.toString().padLeft(2, '0');
  if (hours == 0) return '$minutes:$ss';
  return '$hours:${minutes.toString().padLeft(2, '0')}:$ss';
}

/// The length of a video as a screen reader says it, such as `1 minute 5 seconds`.
///
/// It rounds like [formatMediaDuration] and returns null for the same inputs. A part that is zero
/// is left out, so one hour is `1 hour`.
String? speakMediaDuration(Duration? duration) {
  final total = _wholeSeconds(duration);
  if (total == null) return null;
  String unit(int count, String name) => '$count $name${count == 1 ? '' : 's'}';
  final hours = total ~/ 3600;
  final minutes = total % 3600 ~/ 60;
  final seconds = total % 60;
  return <String>[
    if (hours > 0) unit(hours, 'hour'),
    if (minutes > 0) unit(minutes, 'minute'),
    if (seconds > 0) unit(seconds, 'second'),
  ].join(' ');
}
