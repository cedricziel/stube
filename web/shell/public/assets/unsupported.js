// Runs only in browsers without ES modules (`nomodule`), so it stays ES5; main.ts handles the rest.
var unsupported = document.getElementById("unsupported");
if (unsupported) unsupported.className += " shown";
