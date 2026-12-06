/** Gzip budgets (design D18): the entry chunk plus everything it imports statically. */
import { gzipSync } from "node:zlib";
import type { Rolldown } from "vite";

/** The default budget for a module bundle, in bytes. */
export const DEFAULT_BUDGET = 60_000;

const kb = (bytes: number): string => `${(bytes / 1000).toFixed(1)} KB`;

/** Gzip size by file name of the entry chunk and its static imports inside `bundle`. */
function staticGzipSizes(bundle: Rolldown.OutputBundle): Map<string, number> {
  const sizes = new Map<string, number>();
  const visit = (fileName: string): void => {
    const file = bundle[fileName];
    if (file?.type !== "chunk" || sizes.has(fileName)) return;
    sizes.set(fileName, gzipSync(file.code).length);
    file.imports.forEach(visit);
  };
  for (const file of Object.values(bundle))
    if (file.type === "chunk" && file.isEntry) visit(file.fileName);
  return sizes;
}

/** Why the bundle is over `budget`, or undefined when it fits. */
export function budgetError(
  id: string,
  bundle: Rolldown.OutputBundle,
  budget: number,
): string | undefined {
  const sizes = staticGzipSizes(bundle);
  const total = [...sizes.values()].reduce((sum, size) => sum + size, 0);
  if (total <= budget) return undefined;
  const parts = [...sizes]
    .map(([file, size]) => `${file} ${kb(size)}`)
    .join(", ");
  return `${id}: entry and static imports are ${kb(total)} gzip (${parts}), over the budget of ${kb(budget)}`;
}
