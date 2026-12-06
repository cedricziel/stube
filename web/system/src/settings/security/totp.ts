/** TOTP setup as the server checks it (`stube-identity` `authn::totp`): 160 bits, SHA-1, 6 digits, 30 s. */
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** A new secret in unpadded base32 (32 characters). */
export function newSecret(): string {
  let out = "";
  let buffer = 0;
  let bits = 0;
  for (const byte of crypto.getRandomValues(new Uint8Array(20))) {
    buffer = ((buffer << 8) | byte) & 0xfff;
    bits += 8;
    while (bits >= 5) out += ALPHABET.charAt((buffer >>> (bits -= 5)) & 31);
  }
  return out;
}

/** The provisioning URI authenticator apps open, with the parameters the server checks. */
export const otpauthUri = (account: string, secret: string): string =>
  `otpauth://totp/Stube:${encodeURIComponent(account)}?secret=${secret}&issuer=Stube&algorithm=SHA1&digits=6&period=30`;

/** The secret in groups of four, easier to type. */
export const grouped = (secret: string): string =>
  (secret.match(/.{1,4}/g) ?? []).join(" ");
