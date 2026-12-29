"use strict";
(() => {
  const texts = document.currentScript.dataset;
  const button = document.getElementById("copy-codes");
  if (!button || !navigator.clipboard) return;
  const status = document.getElementById("copy-status");
  button.hidden = false;
  button.addEventListener("click", async () => {
    const codes = [...document.querySelectorAll(texts.from || ".codes code")].map((code) => code.textContent);
    try {
      await navigator.clipboard.writeText(codes.join("\n"));
      status.textContent = texts.copied;
    } catch {
      status.textContent = texts.failed;
    }
  });
})();
