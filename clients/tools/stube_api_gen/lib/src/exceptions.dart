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
}

/// Gaps a named operation may have, and why.
class GeneratorException {
  /// An operation that may have [gaps] because of [reason].
  const GeneratorException(this.gaps, this.reason);

  /// The gaps the operation may have; it must have each of them.
  final Set<GeneratorGap> gaps;

  /// Why the generator may leave these constructs out for this operation.
  final String reason;
}

/// The operations that may use constructs the generator cannot express, by `operationId`.
///
/// The generator fails on any other operation with such a construct, so a new route cannot
/// lose its body or a header silently. Each entry keeps today's generated output; an entry
/// whose operation vanished or no longer has the listed gap fails generation too, so this
/// list stays honest.
const Map<String, GeneratorException> generatorExceptions = {
  'headFile': GeneratorException({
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
  'createUpload': GeneratorException(
    {GeneratorGap.unsupportedHeader},
    '2026-12-13: Upload-Length, Upload-Complete, Stube-Blake3, Repr-Digest and the interop header are not arguments; the Dart client always creates with an empty body.',
  ),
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
