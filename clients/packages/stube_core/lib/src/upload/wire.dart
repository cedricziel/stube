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

/// The `max-size` member of an `Upload-Limit` dictionary, or null when there is not exactly
/// one such member with a plain integer value (a repeated header line is joined by
/// `, `, so a repeat shows up as a second member).
int? parseMaxSize(String? value) {
  int? found;
  var members = 0;
  for (final member in (value ?? '').split(',')) {
    final parts = member.trim().split('=');
    if (parts.first != 'max-size') continue;
    members++;
    found = parts.length == 2 ? parseUploadInt(parts[1]) : null;
  }
  return members == 1 ? found : null;
}

/// The largest size the client declares: what [parseUploadInt] reads back.
const maxUploadSize = 999999999999999;

/// Whether [blake3] is 64 lowercase hex digits and [size] is within `0..maxUploadSize`.
bool isValidUploadInput(String blake3, int size) =>
    RegExp(r'^[0-9a-f]{64}$').hasMatch(blake3) &&
    size >= 0 &&
    size <= maxUploadSize;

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
