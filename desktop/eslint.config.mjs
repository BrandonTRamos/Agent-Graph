import hooks from "eslint-plugin-react-hooks";
import ts from "typescript-eslint";

const files = ["{src,test}/**/*.{ts,tsx,mts,cts,js,jsx,mjs,cjs}"];
const client = "Use invokeOperation or useService from desktop/src/service.ts.";

const load =
  ":matches(ImportExpression, CallExpression[callee.name='require'], TSExternalModuleReference)";

function restrictImports(regex) {
  return ["error", { patterns: [{ regex, message: client }] }];
}

export default [
  {
    files,
    languageOptions: { parser: ts.parser },
    plugins: { "react-hooks": hooks, "@typescript-eslint": ts.plugin },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/no-unused-vars": "error",
      "@typescript-eslint/no-explicit-any": "error",
    },
  },
  {
    files,
    ignores: ["src/service.ts"],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector: `${load} > Literal[value=/@tauri-apps/], ${load} > TemplateLiteral > TemplateElement[value.cooked=/@tauri-apps/]`,
          message: client,
        },
        {
          selector:
            "Identifier[name=/^__TAURI.*__$/], Literal[value=/^__TAURI.*__$/], TemplateLiteral[expressions.length=0] > TemplateElement[value.cooked=/^__TAURI.*__$/]",
          message: client,
        },
      ],
      "no-restricted-imports": restrictImports("(^|/)@tauri-apps/api(/|$)"),
    },
  },
  {
    files: ["src/preview.tsx", "test/**/*.{ts,tsx,mts,cts,js,jsx,mjs,cjs}"],
    rules: {
      "no-restricted-imports": restrictImports(
        "(^|/)@tauri-apps/api(?!/mocks$)(/|$)",
      ),
    },
  },
];
