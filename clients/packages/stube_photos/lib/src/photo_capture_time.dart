/// Keeps the capture clock even when the viewer is in a different time zone.
String? photoCaptureTime(String takenLocal) {
  final clock = RegExp(r'^(\d{4}-\d{2}-\d{2})[ T](\d{1,2}):(\d{2})')
      .firstMatch(takenLocal);
  if (clock == null) return null;
  return "${clock[1]} ${clock[2]!.padLeft(2, '0')}:${clock[3]}";
}
