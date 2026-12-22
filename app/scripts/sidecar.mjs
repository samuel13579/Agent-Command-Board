// Builds the `acb` command and puts it where Tauri bundles it next to the app (bundle.externalBin).
// Every board's bb / bb.cmd calls it, so the app ships it.
import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "../..");
const run = (cmd) => execSync(cmd, { cwd: root, stdio: "inherit" });
const host = /host: (\S+)/.exec(execSync("rustc -vV").toString())[1];
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const ext = triple.includes("windows") ? ".exe" : "";
const debug = process.env.TAURI_ENV_DEBUG === "true";
const profile = debug ? "debug" : "release";
const flag = debug ? "" : " --release";
const out = path.join(root, "app", "src-tauri", "binaries", `acb-${triple}${ext}`);
// Honour CARGO_TARGET_DIR (bots build in their own target-* folders); else a stale acb from ./target gets bundled.
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(root, process.env.CARGO_TARGET_DIR) : path.join(root, "target");
fs.mkdirSync(path.dirname(out), { recursive: true });

if (triple === "universal-apple-darwin") {
  const parts = ["aarch64-apple-darwin", "x86_64-apple-darwin"].map((t) => {
    run(`cargo build -p acb-cli${flag} --target ${t}`);
    return path.join(targetDir, t, profile, "acb");
  });
  run(`lipo -create -output "${out}" "${parts[0]}" "${parts[1]}"`);
} else {
  const cross = triple !== host;
  run(`cargo build -p acb-cli${flag}${cross ? ` --target ${triple}` : ""}`);
  fs.copyFileSync(path.join(targetDir, ...(cross ? [triple] : []), profile, `acb${ext}`), out);
}
console.log(`acb -> ${path.relative(root, out)}`);
