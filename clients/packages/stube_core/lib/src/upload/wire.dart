/// A non-negative integer header such as `Upload-Offset`, or null when it is anything
/// else.
int? parseUploadInt(String? value) {
  if (value == null || !RegExp(r'^[0-9]{1,15}$').hasMatch(value)) {
    return null;
  }
  return int.parse(value);
}

/// `Upload-Complete`: `?1` is true, `?0` is false, anything else is null.
bool? parseUploadComplete(String? value) => switch (value) {
  '?1' => true,
  '?0' => false,
  _ => null,
};

/// The one member [name] of an `Upload-Limit` dictionary: no member is fine (a null value),
/// one with a plain integer is its value, and a repeat (a repeated header line is joined by
/// `, `) or a malformed value is not valid.
({int? value, bool valid}) _member(String? dictionary, String name) {
  int? found;
  var members = 0;
  for (final member in (dictionary ?? '').split(',')) {
    final parts = member.trim().split('=');
    if (parts.first != name) continue;
    members++;
    found = parts.length == 2 ? parseUploadInt(parts[1]) : null;
  }
  return members == 0
      ? (value: null, valid: true)
      : (value: found, valid: members == 1 && found != null);
}

/// The `max-size` member of an `Upload-Limit` dictionary, or null when there is not exactly
/// one such member with a plain integer value.
int? parseMaxSize(String? value) {
  final member = _member(value, 'max-size');
  return member.valid ? member.value : null;
}

/// The `min-append-size` and `max-append-size` members (each null when absent), or null
/// when one is malformed or repeated, the maximum is zero, or the minimum exceeds it.
({int? min, int? max})? parseAppendSizes(String? value) {
  final min = _member(value, 'min-append-size');
  final max = _member(value, 'max-append-size');
  if (!min.valid || !max.valid) return null;
  // An append of at most nothing can never finish, so it is not a limit.
  if (max.value == 0) return null;
  if (min.value != null && max.value != null && min.value! > max.value!) {
    return null;
  }
  return (min: min.value, max: max.value);
}

/// A `Retry-After` of whole seconds (the HTTP-date form is not read), or null when it is
/// missing, zero, not a plain number or too large to be one.
Duration? parseRetryAfter(String? value) {
  if (value == null || !RegExp(r'^[0-9]{1,9}$').hasMatch(value)) return null;
  final seconds = int.parse(value);
  return seconds > 0 ? Duration(seconds: seconds) : null;
}

/// The largest size the client declares: what [parseUploadInt] reads back.
const maxUploadSize = 999999999999999;

/// Whether [blake3] is 64 lowercase hex digits.
bool isValidBlake3Hex(String blake3) =>
    RegExp(r'^[0-9a-f]{64}$').hasMatch(blake3);

/// Whether [blake3] is 64 lowercase hex digits and [size] is within `0..maxUploadSize`.
bool isValidUploadInput(String blake3, int size) =>
    isValidBlake3Hex(blake3) && size >= 0 && size <= maxUploadSize;

/// Whether [value] is the route the server gives an upload: `/api/v1/uploads/` and a
/// lowercase hyphenated UUID, nothing before, after or encoded in it.
bool isUploadRoute(String value) => RegExp(
  r'^/api/v1/uploads/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
).hasMatch(value);

/// Whether [value] is one server path: a single leading `/`, no scheme or authority.
bool isServerPath(String value) => RegExp(r'^/(?!/)[^\s\\]*$').hasMatch(value);

final _plainUri = RegExp(r'^[A-Za-z0-9:/._#~?=&%+@-]{1,200}$');

/// [type] when it is a short plain URI, else `about:blank`.
String safeProblemType(String type) =>
    _plainUri.hasMatch(type) ? type : 'about:blank';
