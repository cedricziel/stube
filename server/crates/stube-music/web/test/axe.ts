// A copy of `web/packages/ui/test/axe.ts`; test helpers are not part of `@stube/ui`'s exports.
import axe from "axe-core";

/**
 * axe violations inside `container`, as `<rule>: <help>` lines. jsdom has no layout, so
 * colour contrast is left to the token contrast check and the end-to-end axe scans; `region`
 * is off because a component under test is not inside a page landmark.
 */
export async function axeViolations(container: Element): Promise<string[]> {
  const results = await axe.run(container, {
    rules: { "color-contrast": { enabled: false }, region: { enabled: false } },
  });
  return results.violations.map((v) => `${v.id}: ${v.help}`);
}
