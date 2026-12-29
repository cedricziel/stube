import type { Rule, Scope } from "eslint";

type Of<T extends Rule.Node["type"]> = Extract<Rule.Node, { type: T }>;

/** A path of the API document: `/api/v1/…` or `/api/<module>/v1/…`. */
const API_PATH = /^\/api\/(?:[a-z][a-z0-9-]*\/)?v\d+(?:\/|$|\?)/;
/** The methods of `createApiClient`; their first argument is a path of the document. */
const OPERATIONS = new Set(["GET", "PUT", "POST", "DELETE", "PATCH"]);

const holdsPath = (node: { type: string } | null | undefined): boolean => {
  if (node?.type === "Literal") {
    const { value } = node as Of<"Literal">;
    return typeof value === "string" && API_PATH.test(value);
  }
  return (
    node?.type === "TemplateLiteral" &&
    (node as Of<"TemplateLiteral">).quasis.some((part) =>
      API_PATH.test(part.value.cooked ?? part.value.raw),
    )
  );
};

/** Whether `node` is the path of a generated operation, or of its type. */
const isOperation = (node: Rule.Node): boolean => {
  const parent: { type: string } | null = node.parent;
  if (parent?.type === "TSLiteralType") return true;
  if (parent?.type !== "CallExpression") return false;
  const { callee, arguments: args } = parent as Of<"CallExpression">;
  return (
    args[0] === node &&
    callee.type === "MemberExpression" &&
    callee.property.type === "Identifier" &&
    OPERATIONS.has(callee.property.name)
  );
};

/** Whether a call names an HTTP method and then what may be a path: `call(api, "GET", path)`. */
const isSender = ({ arguments: args }: Of<"CallExpression">): boolean =>
  args.some((arg, at) => {
    const next = args[at + 1];
    if (
      arg.type !== "Literal" ||
      !OPERATIONS.has(String(arg.value)) ||
      next === undefined
    )
      return false;
    return next.type !== "Literal" || typeof next.value === "string";
  });

/** `import type { … }` or `import { type … }`: it is gone at run time, so it is no path. */
const isTypeImport = (node: object | null): boolean =>
  node !== null && "importKind" in node && node.importKind === "type";

/** Whether `variable` stands for an API path: a constant here, or a `base` of another file. */
const isPathConstant = ({ defs }: Scope.Variable): boolean =>
  defs.some((def) =>
    def.type === "ImportBinding"
      ? def.node.type === "ImportSpecifier" &&
        !isTypeImport(def.node) &&
        !isTypeImport(def.parent) &&
        def.node.imported.type === "Identifier" &&
        /^base$/i.test(def.node.imported.name)
      : def.type === "Variable" && holdsPath(def.node.init),
  );

/**
 * API requests go through the generated client, whose types follow the server (client-architecture
 * design D17). `eslint-suppressions.json` counts the hand-written paths left; it may only shrink.
 */
export const generatedClient: Rule.RuleModule = {
  meta: {
    type: "problem",
    docs: { description: "Disallow hand-written API paths." },
    schema: [],
    messages: {
      found:
        "Hand-written API path: call it through `createApiClient` of `@stube/sdk/client`. " +
        "For bytes, uploads and links, disable this rule on the line and say why.",
    },
  },
  create(context) {
    const check = (node: Rule.Node): void => {
      if (holdsPath(node) && !isOperation(node))
        context.report({ node, messageId: "found" });
    };
    return {
      Literal: check,
      TemplateLiteral: check,
      CallExpression(node) {
        // One that names the whole path counts once, by its path.
        if (isSender(node) && !node.arguments.some(holdsPath))
          context.report({ node, messageId: "found" });
      },
      "Program:exit"() {
        for (const scope of context.sourceCode.scopeManager.scopes)
          for (const variable of scope.variables)
            if (isPathConstant(variable))
              for (const { identifier, init } of variable.references)
                if (!init)
                  context.report({
                    node: identifier,
                    messageId: "found",
                  });
      },
    };
  },
};
