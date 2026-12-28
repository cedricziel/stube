"use strict";
(() => {
  const button = document.getElementById("copy-codes");
  if (!button || !navigator.clipboard) return;
  const status = document.getElementById("copy-status");
  button.hidden = false;
  button.addEventListener("click", async () => {
    const codes = [...document.querySelectorAll(".codes code")].map((code) => code.textContent);
    try {
      await navigator.clipboard.writeText(codes.join("\n"));
      status.textContent = "Codes copied.";
    } catch {
      status.textContent = "The codes could not be copied. Select them and copy them.";
    }
  });
})();
