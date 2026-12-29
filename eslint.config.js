import js from "@eslint/js";
import globals from "globals";
import tseslint from "typescript-eslint";
import reactHooks from "eslint-plugin-react-hooks";

export default tseslint.config(
  {
    ignores: [
      "dist/**",
      ".claude/**",
      "extension/dist/**",
      "src-tauri/**",
      "graphify-out/**",
      "node_modules/**",
      "coverage/**",
    ],
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: { globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: {
      "react-hooks/rules-of-hooks": "error",
      "react-hooks/exhaustive-deps": "warn",
      "@typescript-eslint/no-explicit-any": "warn",
      "@typescript-eslint/no-unused-vars": [
        "error",
        { argsIgnorePattern: "^_", caughtErrors: "none" },
      ],
    },
  },
  {
    // browser extension: classic scripts using the `chrome` global
    files: ["extension/*.js"],
    languageOptions: {
      sourceType: "script",
      globals: {
        ...globals.browser,
        ...globals.serviceworker,
        chrome: "readonly",
        module: "readonly",
        BystroLib: "readonly",
        BystroScan: "readonly",
      },
    },
    rules: { "@typescript-eslint/no-unused-vars": ["error", { caughtErrors: "none" }] },
  },
  {
    files: [
      "extension/**/*.mjs",
      "e2e/**/*.mjs",
      "e2e-app/**/*.mjs",
      "e2e-firefox/**/*.mjs",
      "scripts/**/*.mjs",
      "*.js",
      "*.mjs",
      "*.config.ts",
    ],
    languageOptions: { globals: globals.node },
  },
  {
    // functions passed to worker.evaluate() run inside the extension's service worker
    files: ["e2e/**/*.mjs", "e2e-firefox/**/*.mjs"],
    languageOptions: { globals: { chrome: "readonly", refreshStatus: "readonly" } },
  }
);
