export function lists() {
  return Response.json({
    items: ["shopping", "chores"].map((legacy, i) => ({
      name: i ? "Chores" : "Shopping",
      legacy,
      id: legacy,
      revision: 1,
    })),
    next_cursor: null,
  });
}
