// The token of a device setup link: takes it out of the address, shows what it is for,
// and puts it into the form that the person sends.
"use strict";
(() => {
  const part = (name) => document.getElementById(`setup-${name}`);
  const show = (name) => {
    for (const each of ["checking", "failed", "missing", "dead", "used", "ready"]) {
      part(each).hidden = each !== name;
    }
  };
  const sent = part("sent").querySelector("p");
  const again = part("sent").querySelector("button");

  // Another link opened in this tab changes only the fragment.
  addEventListener("hashchange", () => location.reload());
  const token = location.hash.slice(1);
  history.replaceState(null, "", location.pathname + location.search);
  if (!token) return show("missing");

  // An iPad calls itself a Mac, but only the iPad has a touch screen. Anything else
  // sees the steps for all.
  const here = navigator.userAgent.includes("Android")
    ? "android"
    : /^(Mac|iP)/.test(navigator.platform)
      ? navigator.maxTouchPoints > 1
        ? "phone"
        : "mac"
      : null;
  for (const step of here ? document.querySelectorAll("[data-on]") : []) {
    step.hidden = !step.dataset.on.split(" ").includes(here);
  }

  const check = async () => {
    show("checking");
    const response = await fetch("/device-setup/details", {
      method: "POST",
      credentials: "omit",
      redirect: "error",
      body: new URLSearchParams({ token }),
    }).catch(() => null);
    if (response?.status === 404) return show(sent.textContent ? "used" : "dead");
    const answer = await response?.json().catch(() => null);
    if (!response?.ok || !answer) {
      part("failed").querySelector("p").textContent =
        answer?.message ?? "Stube could not be reached. Check your connection.";
      return show("failed");
    }
    const list = (names = []) => names.join(", ").replace(/, ([^,]*)$/, " and $1");
    const values = { ...answer, apps: list(answer.apps), own: list(answer.own) };
    part("own").hidden = !values.own;
    for (const place of part("ready").querySelectorAll("[data-of]")) {
      place.textContent = values[place.dataset.of];
    }
    part("ready").querySelector("[name=token]").value = token;
    // The link still works, so no file was made.
    sent.textContent = "";
    again.hidden = true;
    show("ready");
  };

  part("failed").querySelector("button").addEventListener("click", check);
  part("ready").querySelector("form").addEventListener("submit", (event) => {
    // The link works once: a second tap would replace this page with an error.
    if (sent.textContent) return event.preventDefault();
    sent.textContent = event.submitter?.value
      ? "The next page opens DAVx5."
      : "The file is on its way. Now follow the next step above.";
    again.textContent = event.submitter?.value ? "No page opened" : "No file arrived";
    again.hidden = false;
  });
  again.addEventListener("click", check);
  check();
})();
