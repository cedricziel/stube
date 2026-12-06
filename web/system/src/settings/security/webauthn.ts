/**
 * Passkey registration in the browser, encoded as the server's sign-in pages do
 * (`stube-identity/static/webauthn.js`): binary fields travel as unpadded base64url.
 */

interface DescriptorJson {
  readonly type: PublicKeyCredentialType;
  readonly id: string;
  readonly transports?: AuthenticatorTransport[];
}

/** `options.publicKey` of `POST /api/v1/me/passkeys/registration`. */
export interface CreationOptionsJson extends Omit<
  PublicKeyCredentialCreationOptions,
  "challenge" | "user" | "excludeCredentials"
> {
  readonly challenge: string;
  readonly user: {
    readonly id: string;
    readonly name: string;
    readonly displayName: string;
  };
  readonly excludeCredentials?: readonly DescriptorJson[];
}

export interface RegistrationStart {
  readonly ceremony: string;
  readonly options: { readonly publicKey: CreationOptionsJson };
}

/** The `credential` that `POST /api/v1/me/passkeys/registration/finish` takes. */
export interface RegistrationCredential {
  readonly id: string;
  readonly rawId: string;
  readonly type: string;
  readonly response: {
    readonly attestationObject: string;
    readonly clientDataJSON: string;
  };
  readonly extensions: AuthenticationExtensionsClientOutputs;
}

const decode = (value: string): ArrayBuffer => {
  const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
  return Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)).buffer;
};

const encode = (buffer: ArrayBuffer): string =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

/** Whether this browser can create passkeys at all. */
export const passkeysSupported = (): boolean =>
  typeof globalThis.PublicKeyCredential === "function";

/**
 * Asks the browser for a new passkey; null when the person cancels. Other browser failures
 * reject, such as `InvalidStateError` for a device that already holds one of the account.
 */
export async function createPasskey(
  options: CreationOptionsJson,
  signal?: AbortSignal,
): Promise<RegistrationCredential | null> {
  const publicKey: PublicKeyCredentialCreationOptions = {
    ...options,
    challenge: decode(options.challenge),
    user: { ...options.user, id: decode(options.user.id) },
    excludeCredentials: (options.excludeCredentials ?? []).map((c) => ({
      ...c,
      id: decode(c.id),
    })),
  };
  const created = (await navigator.credentials
    .create({ publicKey, ...(signal ? { signal } : {}) })
    .catch((error: unknown) => {
      if (
        error instanceof DOMException &&
        (error.name === "NotAllowedError" || error.name === "AbortError")
      )
        return null;
      throw error;
    })) as PublicKeyCredential | null;
  if (!created) return null;
  const response = created.response as AuthenticatorAttestationResponse;
  return {
    id: created.id,
    rawId: encode(created.rawId),
    type: created.type,
    response: {
      attestationObject: encode(response.attestationObject),
      clientDataJSON: encode(response.clientDataJSON),
    },
    extensions: created.getClientExtensionResults(),
  };
}
