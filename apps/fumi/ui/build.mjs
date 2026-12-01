// 画面の組み立て。dist/ に index.html・app.js・style.css を置く（CSP のため、すべて同じ生成元から読む）
import * as esbuild from "esbuild";
import { copyFileSync, mkdirSync } from "node:fs";

mkdirSync("dist", { recursive: true });
await esbuild.build({
  entryPoints: ["src/main.tsx"],
  bundle: true,
  minify: true,
  format: "iife",
  target: "es2020",
  outfile: "dist/app.js",
  loader: { ".ftl": "text" },
  jsx: "automatic",
  jsxImportSource: "preact",
  legalComments: "none",
});
copyFileSync("index.html", "dist/index.html");
copyFileSync("style.css", "dist/style.css");
console.log("built dist/");
