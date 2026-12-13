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

/// The `max-size` member of an `Upload-Limit` dictionary, or null.
int? parseMaxSize(String? value) {
  final match = RegExp(r'(?:^|,)\s*max-size=([0-9]{1,15})\s*(?:,|$)')
      .firstMatch(value ?? '');
  return match == null ? null : int.parse(match.group(1)!);
}

/// Whether [value] is one server path: a single leading `/`, no scheme or authority.
bool isServerPath(String value) => RegExp(r'^/(?!/)[^\s\\]*$').hasMatch(value);

final _plainUri = RegExp(r'^[A-Za-z0-9:/._#~?=&%+@-]{1,200}$');

/// [type] when it is a short plain URI, else `about:blank`.
String safeProblemType(String type) =>
    _plainUri.hasMatch(type) ? type : 'about:blank';
