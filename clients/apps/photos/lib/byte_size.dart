/// A size in decimal units, one decimal below 100: "512 B", "3.2 kB", "120 MB".
///
/// The one way Photos says how big something is, so the same file never reads "274.6 KiB" in one
/// place and "281 kB" in another.
String byteSize(int bytes) {
  if (bytes < 1000) return '$bytes B';
  const units = ['kB', 'MB', 'GB', 'TB'];
  var value = bytes / 1000;
  var unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return '${value >= 100 ? value.round() : value.toStringAsFixed(1)} ${units[unit]}';
}
