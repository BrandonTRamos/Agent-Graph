import hooks from "eslint-plugin-react-hooks";
import ts from "typescript-eslint";

export default [
  {
    files: ["{src,test}/**/*.{ts,tsx,mts,cts,js,jsx,mjs,cjs}"],
    languageOptions: { parser: ts.parser },
    plugins: { "react-hooks": hooks, "@typescript-eslint": ts.plugin },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "error",
      "@typescript-eslint/no-unused-vars": "error",
      "@typescript-eslint/no-explicit-any": "error",
    },
  },
];
