/** TOTP setup as the server checks it (`stube-identity` `authn::totp`): 160 bits, SHA-1, 6 digits, 30 s. */
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** A new secret in unpadded base32 (32 characters). */
export function newSecret(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(20));
  let bits = "";
  for (const byte of bytes) bits += byte.toString(2).padStart(8, "0");
  return (bits.match(/.{5}/g) ?? [])
    .map((chunk) => ALPHABET[parseInt(chunk, 2)])
    .join("");
}

/** The provisioning URI authenticator apps open, as the server builds it. */
export const otpauthUri = (username: string, secret: string): string =>
  `otpauth://totp/Stube:${username}?secret=${secret}&issuer=Stube&algorithm=SHA1&digits=6&period=30`;

/** The secret in groups of four, easier to type. */
export const grouped = (secret: string): string =>
  (secret.match(/.{1,4}/g) ?? []).join(" ");
