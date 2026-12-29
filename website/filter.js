const filters = document.querySelector("#filters");
const query = filters.querySelector("input");
const select = filters.querySelector("select");
const tables = document.querySelectorAll(".matrix table");

const rows = Array.from(tables).flatMap(table =>
  Array.from(table.tBodies[0].rows, row => {
    const cells = Array.from(row.cells, cell => cell.textContent);
    return { row, text: cells.slice(0, 2).join(" ").normalize("NFKC").toLowerCase(), states: cells.slice(2, -1) };
  })
);

for (const state of new Set(rows.flatMap(r => r.states))) {
  if (state !== "—") select.add(new Option(state === "U" ? "Unverified" : state, state));
}

function update() {
  const term = query.value.trim().normalize("NFKC").toLowerCase();
  let count = 0;
  for (const { row, text, states } of rows) {
    row.hidden = !text.includes(term) || !!select.value && !states.includes(select.value);
    if (!row.hidden) count++;
  }
  for (const table of tables) {
    table.closest("section").hidden = !table.querySelector("tbody tr:not([hidden])");
  }
  filters.querySelector("[role=status]").textContent = count ? `${count} of ${rows.length} rows` : "No matches. Try another search or clear the filters.";
}
filters.addEventListener("input", update);
filters.querySelector("button").onclick = () => {
  query.value = select.value = "";
  update();
  query.focus();
};
filters.hidden = false;
update();
