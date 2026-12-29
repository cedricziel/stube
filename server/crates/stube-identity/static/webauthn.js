// Passkey sign-in for /login (button) and /login/password (autofill, where
// the browser supports conditional mediation). Everything else on the
// sign-in pages works without JavaScript, so the pages are written for that and
// this script rewords them where a passkey can be used.
"use strict";

(() => {
  // A translated page gives the script its texts; the others are in English.
  const texts = {
    notAdded: "No passkey was added.",
    refused: "That passkey could not be added.",
    unavailable: "A passkey cannot be added right now.",
    signInUnavailable: "Passkey sign-in is unavailable.",
    notUsed: "No passkey was used.",
    notSignedIn: "That passkey did not sign you in.",
    ...document.currentScript.dataset,
  };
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
      if (mediation !== "conditional") {
        showError(start.body.message || texts.signInUnavailable);
      }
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
      if (mediation !== "conditional") showError(texts.notUsed);
      return;
    } finally {
      if (renew) clearTimeout(renew);
    }
    const response = assertion.response;
    const finish = await postJson("/login/passkey/finish", {
      ceremony: start.body.ceremony,
      // A re-rendered form has no query; its hidden field keeps `next`.
      next:
        new URLSearchParams(window.location.search).get("next") ||
        document.querySelector('input[name="next"]')?.value ||
        null,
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
      showError(finish.body.message || texts.notSignedIn);
    }
  };

  // Asks the authenticator for a passkey; null when the person cancels.
  const createPasskey = async (publicKey) => {
    publicKey.challenge = b64urlToBytes(publicKey.challenge);
    publicKey.user.id = b64urlToBytes(publicKey.user.id);
    for (const credential of publicKey.excludeCredentials || []) {
      credential.id = b64urlToBytes(credential.id);
    }
    let created;
    try {
      created = await navigator.credentials.create({ publicKey });
    } catch {
      showError(texts.notAdded);
      return null;
    }
    return {
      id: created.id,
      rawId: bytesToB64url(created.rawId),
      type: created.type,
      response: {
        attestationObject: bytesToB64url(created.response.attestationObject),
        clientDataJSON: bytesToB64url(created.response.clientDataJSON),
      },
      extensions: created.getClientExtensionResults(),
    };
  };

  const register = async () => {
    const csrf = document.getElementById("passkey-register-csrf").value;
    const name = document.getElementById("passkey-name").value;
    const start = await postJson("/account/security/passkeys/start", { csrf });
    if (start.body.redirect && !start.ok) {
      window.location.assign(start.body.redirect);
      return;
    }
    if (!start.ok || !start.body.options || !start.body.options.publicKey) {
      showError(start.body.message || texts.unavailable);
      return;
    }
    const credential = await createPasskey(start.body.options.publicKey);
    if (!credential) return;
    const finish = await postJson("/account/security/passkeys/finish", {
      csrf,
      ceremony: start.body.ceremony,
      name,
      credential,
    });
    if (finish.ok || finish.body.redirect) {
      window.location.assign(finish.body.redirect || "/account/security");
    } else {
      showError(finish.body.message || texts.refused);
    }
  };

  // On an invitation page the account does not exist until the passkey is saved.
  const signUp = async (action) => {
    const username = document.getElementById("username");
    const displayName = document.getElementById("display_name");
    if (!username.reportValidity() || !displayName.reportValidity()) return;
    const start = await postJson(`${action}/passkey/start`, {
      username: username.value,
      display_name: displayName.value,
    });
    if (!start.ok || !start.body.options || !start.body.options.publicKey) {
      showError(start.body.message || texts.unavailable);
      return;
    }
    const credential = await createPasskey(start.body.options.publicKey);
    if (!credential) return;
    const finish = await postJson(`${action}/passkey/finish`, {
      ceremony: start.body.ceremony,
      credential,
    });
    if (finish.ok) {
      window.location.assign(finish.body.redirect || "/");
    } else {
      showError(finish.body.message || texts.refused);
    }
  };

  // Shows a passkey button as the page's main way, in words that name it.
  const offerPasskey = (button) => {
    button.hidden = false;
    button.classList.add("primary");
    for (const other of document.querySelectorAll("[data-yields-to-passkey]")) {
      other.classList.remove("primary");
    }
    for (const element of document.querySelectorAll("[data-passkey-only]")) {
      element.hidden = false;
    }
    for (const element of document.querySelectorAll("[data-passkey-text]")) {
      element.textContent = element.dataset.passkeyText;
    }
  };

  document.addEventListener("DOMContentLoaded", async () => {
    if (!window.PublicKeyCredential) return;
    const registerButton = document.getElementById("passkey-register");
    if (registerButton) {
      registerButton.hidden = false;
      registerButton.addEventListener("click", register);
    }
    const signUpButton = document.getElementById("invite-passkey");
    if (signUpButton) {
      offerPasskey(signUpButton);
      signUpButton.addEventListener("click", () => signUp(signUpButton.dataset.action));
    }
    const button = document.getElementById("passkey-sign-in");
    if (button) {
      offerPasskey(button);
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
