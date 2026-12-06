// Passkey sign-in for /login (button) and /login/password (autofill, where
// the browser supports conditional mediation). Everything else on the
// sign-in pages works without JavaScript.
"use strict";

(() => {
  const b64urlToBytes = (value) => {
    const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
    const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
    return Uint8Array.from(atob(padded), (c) => c.charCodeAt(0));
  };
  const bytesToB64url = (buffer) => {
    let binary = "";
    for (const byte of new Uint8Array(buffer)) binary += String.fromCharCode(byte);
    return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };

  const postJson = async (url, body) => {
    const response = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      credentials: "same-origin",
      redirect: "error",
      body: JSON.stringify(body),
    }).catch(() => null);
    if (!response) return { ok: false, body: {} };
    return { ok: response.ok, body: await response.json().catch(() => ({})) };
  };

  const showError = (message) => {
    const element = document.getElementById("passkey-error");
    if (element) {
      element.textContent = message;
      element.hidden = false;
    }
  };

  // The server keeps a ceremony for 5 minutes; a pending conditional request
  // is renewed before that, so the assertion always matches a live ceremony.
  const CONDITIONAL_RENEW_MS = 4 * 60 * 1000;
  let conditional = null;

  const signIn = async (mediation) => {
    if (conditional) conditional.abort();
    const controller = new AbortController();
    if (mediation === "conditional") conditional = controller;
    const start = await postJson("/login/passkey/start", {});
    if (!start.ok || !start.body.options || !start.body.options.publicKey) {
      showError(start.body.message || "Passkey sign-in is not available right now.");
      return;
    }
    const publicKey = start.body.options.publicKey;
    publicKey.challenge = b64urlToBytes(publicKey.challenge);
    for (const credential of publicKey.allowCredentials || []) {
      credential.id = b64urlToBytes(credential.id);
    }
    let assertion;
    let renew = null;
    if (mediation === "conditional") {
      renew = setTimeout(() => signIn("conditional"), CONDITIONAL_RENEW_MS);
    }
    try {
      assertion = await navigator.credentials.get({
        publicKey,
        mediation,
        signal: controller.signal,
      });
    } catch {
      if (mediation !== "conditional") showError("No passkey was used.");
      return;
    } finally {
      if (renew) clearTimeout(renew);
    }
    const response = assertion.response;
    const finish = await postJson("/login/passkey/finish", {
      ceremony: start.body.ceremony,
      credential: {
        id: assertion.id,
        rawId: bytesToB64url(assertion.rawId),
        type: assertion.type,
        response: {
          authenticatorData: bytesToB64url(response.authenticatorData),
          clientDataJSON: bytesToB64url(response.clientDataJSON),
          signature: bytesToB64url(response.signature),
          userHandle: response.userHandle ? bytesToB64url(response.userHandle) : null,
        },
        extensions: {},
      },
    });
    if (finish.ok) {
      window.location.assign(finish.body.redirect || "/");
    } else {
      showError(finish.body.message || "That passkey did not sign you in.");
    }
  };

  document.addEventListener("DOMContentLoaded", async () => {
    if (!window.PublicKeyCredential) return;
    const button = document.getElementById("passkey-sign-in");
    if (button) {
      button.hidden = false;
      button.addEventListener("click", () => signIn("optional"));
    }
    const autofill = document.querySelector('input[autocomplete~="webauthn"]');
    if (
      autofill &&
      PublicKeyCredential.isConditionalMediationAvailable &&
      (await PublicKeyCredential.isConditionalMediationAvailable())
    ) {
      signIn("conditional");
    }
  });
})();
