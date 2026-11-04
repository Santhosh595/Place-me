import { dirname } from "path";
import { fileURLToPath } from "url";
import { FlatCompat } from "@eslint/eslintrc";

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);

const compat = new FlatCompat({
  baseDirectory: __dirname,
});

const eslintConfig = [
  ...compat.extends("next/core-web-vitals", "next/typescript"),
  {
    ignores: [
      "node_modules/**",
      ".next/**",
      // `next dev`'s own build directory (F7). Excluded for the same reason as
      // `.next`: it is generated build output, not source. Without this, lint
      // reported 210 errors and 3088 warnings, every one of them inside a
      // compiled bundle -- and it did so only while a dev server happened to be
      // running, which is the worst possible way for a lint result to change.
      ".next-dev/**",
      "out/**",
      "build/**",
      "next-env.d.ts",
      // One-off QA scripts written to drive a browser against a running
      // server. They are CommonJS by design -- they run under `node` with no
      // build step -- so the no-require-imports rule below does not apply to
      // them, and all 26 of its errors were in these files. This is the ONLY
      // ignore added for lint: app/, components/, lib/ and crates/ keep every
      // rule they had.
      "qa-output/**",
    ],
  },
];

export default eslintConfig;
