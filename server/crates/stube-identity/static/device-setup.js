// The token of a device setup link: takes it out of the address, shows what it is for,
// and puts it into the form that the person sends.
"use strict";
(() => {
  const part = (name) => document.getElementById(`setup-${name}`);
  const show = (name) => {
    for (const each of ["checking", "failed", "dead", "ready"]) part(each).hidden = each !== name;
  };

  // Another link opened in this tab changes only the fragment.
  addEventListener("hashchange", () => location.reload());
  const token = location.hash.slice(1);
  history.replaceState(null, "", location.pathname + location.search);
  if (!token) return show("dead");

  // An iPad calls itself a Mac, but only the iPad has a touch screen. Anything else
  // sees the steps for both.
  if (/^(Mac|iP)/.test(navigator.platform)) {
    const here = navigator.maxTouchPoints > 1 ? "phone" : "mac";
    for (const steps of document.querySelectorAll("[data-on]")) {
      steps.hidden = steps.dataset.on !== here;
    }
  }

  const check = async () => {
    show("checking");
    const response = await fetch("/device-setup/details", {
      method: "POST",
      credentials: "omit",
      redirect: "error",
      body: new URLSearchParams({ token }),
    }).catch(() => null);
    if (response?.status === 404) return show("dead");
    const answer = await response?.json().catch(() => null);
    if (!response?.ok || !answer) {
      part("failed").querySelector("p").textContent =
        answer?.message ?? "Stube could not be reached. Check your connection.";
      return show("failed");
    }
    const values = { ...answer, apps: answer.apps.join(" and ") };
    for (const place of part("ready").querySelectorAll("[data-of]")) {
      place.textContent = values[place.dataset.of];
    }
    part("ready").querySelector("[name=token]").value = token;
    show("ready");
  };

  part("failed").querySelector("button").addEventListener("click", check);
  part("ready").querySelector("form").addEventListener("submit", (event) => {
    // The link works once: a second tap would replace this page with an error.
    if (part("sent").textContent) return event.preventDefault();
    part("sent").textContent = "The file is on its way. Now follow the next step above.";
  });
  check();
})();
