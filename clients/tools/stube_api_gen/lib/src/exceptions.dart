/// A construct of an operation that the generator cannot express.
enum GeneratorGap {
  /// A method other than get, post, put, patch or delete: no client method is emitted.
  unemittedMethod,

  /// A request body without `application/json` or `application/activity+json` media:
  /// the body is left out of the client method.
  nonJsonRequestBody,

  /// A header parameter other than `Idempotency-Key` and `If-Match`: the client
  /// method declares no argument for it.
  unsupportedHeader,

  /// More than one success response with a different body: one return type cannot
  /// describe them. The method keeps the type of its first success response, or returns
  /// nothing when its entry sets `voidReturn`.
  mixedSuccessResponses,
}

/// Gaps a named operation may have, and why.
class GeneratorException {
  /// An operation that may have [gaps] because of [reason].
  const GeneratorException(
    this.gaps,
    this.reason, {
    this.voidReturn = false,
    this.omitMethod = false,
  });

  /// The gaps the operation may have; it must have each of them.
  final Set<GeneratorGap> gaps;

  /// Why the generator may leave these constructs out for this operation.
  final String reason;

  /// Whether an operation with [GeneratorGap.mixedSuccessResponses] returns nothing. When
  /// false it keeps the type of its first success response, as before the guard.
  final bool voidReturn;

  /// Omit a browser-only operation instead of emitting a method without its body.
  final bool omitMethod;
}

/// The operations that may use constructs the generator cannot express, by `operationId`.
///
/// The generator fails on any other operation with such a construct, so a new route cannot
/// lose its body or a header silently. Each entry keeps today's generated output; an entry
/// whose operation vanished or no longer has the listed gap fails generation too, so this
/// list stays honest.
const Map<String, GeneratorException> generatorExceptions = {
  'replaceFileContent': GeneratorException(
    {GeneratorGap.mixedSuccessResponses},
    'Replacement returns a node. A destination check requires an unkeyed request and an exact 204, so Hub uses StubeClient.send and the generated method keeps its void return.',
    voidReturn: true,
  ),
  'submitFile': GeneratorException(
    {GeneratorGap.nonJsonRequestBody},
    'The guest browser sends raw file bytes. A bodyless method would create an empty file.',
    omitMethod: true,
  ),
  'downloadFileByForm': GeneratorException(
    {GeneratorGap.nonJsonRequestBody},
    'The guest page submits an HTML form so that the browser saves the answer itself; no client calls it.',
    omitMethod: true,
  ),
  'downloadFolderByForm': GeneratorException(
    {GeneratorGap.nonJsonRequestBody},
    'The guest page submits an HTML form so that the browser saves the answer itself; no client calls it.',
    omitMethod: true,
  ),
  'importContacts': GeneratorException(
    {GeneratorGap.nonJsonRequestBody},
    'The Contacts bundle sends the file on web and in Hub. A bodyless method would import nothing.',
    omitMethod: true,
  ),
  'fileText': GeneratorException(
    {GeneratorGap.mixedSuccessResponses},
    'A 202 without the text says to ask again. The Files bundle reads letters on web and in Hub, so no Dart app calls it.',
    omitMethod: true,
  ),
  'headFile': GeneratorException({
    GeneratorGap.unemittedMethod,
    GeneratorGap.unsupportedHeader,
  }, 'HEAD is not emitted; clients read the same validators through GET.'),
  'headTrackStream': GeneratorException({
    GeneratorGap.unemittedMethod,
  }, 'HEAD is not emitted; clients read the same validators through GET.'),
  'headBlob': GeneratorException({
    GeneratorGap.unemittedMethod,
  }, 'HEAD is not emitted; clients read the same validators through GET.'),
  'headUpload': GeneratorException(
    {GeneratorGap.unemittedMethod},
    'HEAD is not emitted; the generated client has no method for the upload offset.',
  ),
  'uploadOptions': GeneratorException(
    {GeneratorGap.unemittedMethod},
    'OPTIONS is not emitted; the generated client does not discover upload capabilities.',
  ),
  'appendUpload': GeneratorException(
    {
      GeneratorGap.unsupportedHeader,
      GeneratorGap.nonJsonRequestBody,
      GeneratorGap.mixedSuccessResponses,
    },
    '2026-12-13: the append sends Upload-Offset, Upload-Complete and the digest headers, an application/partial-upload body and answers 201 with the completion or 204 without a body; the resumable client of task 16.2 drives it by hand, so the method keeps its void signature.',
    voidReturn: true,
  ),
  'createUpload': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    '2026-12-13: Upload-Length, Upload-Complete, Stube-Blake3, Repr-Digest and the interop header are not arguments; the Dart client always creates with an empty body.',
  ),
  'copyNode': GeneratorException(
    {GeneratorGap.mixedSuccessResponses},
    '2026-12-13: 201 (FilesNode) and 202 (FilesCopyAccepted) differ; the method is typed by the first success response only.',
  ),
  'deleteTrashNode': GeneratorException(
    {GeneratorGap.mixedSuccessResponses},
    '2026-12-13: 202 (PurgeAccepted) and 204 (no body) differ; the method is typed by the first success response only.',
  ),
  'deleteCalendarEvent': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'The client sends If-Match only where a response has an ETag, and a deletion has none. The server refuses a deletion without it. The Calendar page sends both itself.',
    omitMethod: true,
  ),
  'removeAdminMount': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'The client sends If-Match only where a response has an ETag, and a deletion has none. The admin page sends it itself; no Dart app calls it.',
    omitMethod: true,
  ),
  'importCalendar': GeneratorException(
    {GeneratorGap.nonJsonRequestBody},
    'The Calendar page sends the bytes of a file itself. A bodyless method would import nothing.',
    omitMethod: true,
  ),
  'deleteRule': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'The client sends If-Match only where a response has an ETag, and a deletion has none. The server refuses a deletion without it. No Dart app calls it yet.',
    omitMethod: true,
  ),
  'deleteContact': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'The client sends If-Match only where a response has an ETag, and a deletion has none. The server refuses a deletion without it. The Contacts page sends both itself.',
    omitMethod: true,
  ),
  'trashNode': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'The client sends If-Match only where a response has an ETag, and a deletion has none. The condition is optional.',
  ),
  'downloadFile': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'Range, If-Range and If-Match are not arguments; the method streams the whole body.',
  ),
  'fileThumbnail': GeneratorException(
    {GeneratorGap.mixedSuccessResponses, GeneratorGap.unsupportedHeader},
    'A 202 without a picture says to ask again. The Files bundle shows previews on web and in Hub, so no Dart app calls it.',
    omitMethod: true,
  ),
  'statNode': GeneratorException({
    GeneratorGap.unsupportedHeader,
  }, 'If-None-Match is not an argument; the method always reads the node.'),
  'updateNode': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    '2026-12-13: Files declares If-Match without returning an ETag, so the client has no validator to send; remove this when updateNode documents an ETag.',
  ),
  'getAssetMotion': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'Range and If-Range are not arguments; the method streams the whole body.',
  ),
  'getAssetOriginal': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    'Range and If-Range are not arguments; the method streams the whole body.',
  ),
};
