// Looks for private data before you publish: home-folder paths, e-mail addresses, keys, and your own private words.
//
//   node scripts/check-public.mjs                      scan the source files
//   node scripts/check-public.mjs --bin <file> [...]   also scan built programs
//   node scripts/check-public.mjs --word <text>        an extra private word (repeatable)
//
// Private words (your name, private project names, folder names) go in `.private-words` in the repo root, one per
// line, `#` for comments; `source: <word>` skips built programs (for ordinary words that libraries contain). That file is git-ignored: never commit it. Outside CI your login name is always checked.
// Exit code: 0 clean, 1 something found, 2 could not check.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");
const args = process.argv.slice(2);
const bins = [];
const words = [];
let into = null;
for (const a of args) {
  if (a === "--bin") into = bins;
  else if (a === "--word") into = words;
  else if (into) {
    into.push(a);
    if (into === words) into = null;
  } else {
    console.error(`unknown argument: ${a}`);
    process.exit(2);
  }
}

const wordFile = path.join(root, ".private-words");
if (fs.existsSync(wordFile)) {
  words.push(...fs.readFileSync(wordFile, "utf8").split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith("#")));
}
// A CI login ("runner") is not private and is an ordinary word.
if (!process.env.CI) words.push(os.userInfo().username);

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
// Names people use as examples in docs and tests.
const EXAMPLE = "(?:you|me|user|name|username|runner|example|ann|alex|bob|public|default|test)";
const PATTERNS = [
  ["home folder path", new RegExp(`[A-Z]:[\\\\/]+Users[\\\\/]+(?!${EXAMPLE}\\b)[A-Za-z0-9._-]+`, "gi")],
  ["home folder path", new RegExp(`(?<![A-Za-z0-9_:.~-])/(?:Users|home)/(?!${EXAMPLE}\\b)[A-Za-z0-9._-]+`, "g")],
  ["e-mail address", /\b[A-Za-z0-9._%+-]+@(?!(?:[A-Za-z0-9-]+\.)*(?:example\.(?:com|org|net)|users\.noreply\.github\.com|anthropic\.com)\b)[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?:com|org|net|edu|gov|io|dev|me|co|uk|de|fr|app)\b/gi],
  ["key or token", /\b(?:sk-[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}|xox[abps]-[A-Za-z0-9-]{10,})\b/g],
  ["private key", /-----BEGIN [A-Z ]*PRIVATE KEY-----/g],
];
const SOURCE_ONLY = /^source:\s*/i;
const sourceOnly = new Set(words.filter((w) => SOURCE_ONLY.test(w)).map((w) => w.replace(SOURCE_ONLY, "").toLowerCase()));
const toPatterns = (list) => list.map((w) => [
  "private word",
  // Whole word for short ones ("ann" is inside "channel"), anywhere for longer ones.
  w.length < 5 ? new RegExp(`(?<![A-Za-z0-9])${escape(w)}(?![A-Za-z0-9])`, "gi") : new RegExp(escape(w), "gi"),
]);
const allWords = [...new Set(words.map((w) => w.replace(SOURCE_ONLY, "").toLowerCase()))];
const wordPatterns = toPatterns(allWords);
const binaryWordPatterns = toPatterns(allWords.filter((w) => !sourceOnly.has(w)));

const SKIP_DIRS = new Set([".git", "node_modules", "target", "dist", "gen", "binaries", ".svelte-kit"]);
const SKIP_FILES = new Set([".private-words"]);

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory()) {
      if (!SKIP_DIRS.has(e.name)) walk(path.join(dir, e.name), out);
    } else if (e.isFile() && !SKIP_FILES.has(e.name)) out.push(path.join(dir, e.name));
  }
  return out;
}

/** What git would publish (tracked plus new, ignored files left out); every file when this is not a git repo yet. */
function sourceFiles() {
  if (fs.existsSync(path.join(root, ".git"))) {
    try {
      const list = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: root, maxBuffer: 1 << 28 });
      return list.toString("utf8").split("\0").filter(Boolean).map((f) => path.join(root, f)).filter((f) => fs.existsSync(f));
    } catch (e) {
      console.error(`git ls-files failed: ${e.message}`);
      process.exit(2);
    }
  }
  return walk(root);
}

const found = [];
function scan(label, text, patterns, lines) {
  for (const [kind, re] of patterns) {
    for (const m of text.matchAll(re)) {
      const where = lines ? `${label}:${text.slice(0, m.index).split("\n").length}` : label;
      found.push({ where, kind, text: m[0].slice(0, 100) });
    }
  }
}

const files = sourceFiles();
for (const f of files) {
  const rel = path.relative(root, f).replaceAll("\\", "/");
  scan(`${rel} (file name)`, rel, wordPatterns, false);
  const buf = fs.readFileSync(f);
  // latin1 keeps every byte, so names inside images and other binary files are found too.
  const binary = buf.includes(0);
  scan(rel, buf.toString(binary ? "latin1" : "utf8"), binary ? wordPatterns : [...PATTERNS, ...wordPatterns], !binary);
}
for (const b of bins) {
  if (!fs.existsSync(b)) {
    console.error(`no such file: ${b}`);
    process.exit(2);
  }
  const buf = fs.readFileSync(b);
  // Windows programs hold text as UTF-8 and as UTF-16 (at even or odd offsets).
  // Only paths and private words: libraries carry their authors' public addresses.
  const pats = [PATTERNS[0], PATTERNS[1], ...binaryWordPatterns];
  scan(b, buf.toString("latin1"), pats, false);
  scan(`${b} (utf-16)`, buf.toString("utf16le"), pats, false);
  scan(`${b} (utf-16)`, buf.subarray(1).toString("utf16le"), pats, false);
}

const counts = new Map();
for (const f of found) {
  const k = `${f.where}: ${f.kind}: ${f.text}`;
  counts.set(k, (counts.get(k) ?? 0) + 1);
}
for (const [k, n] of [...counts].slice(0, 200)) console.log(n > 1 ? `${k}  (x${n})` : k);
console.log(`${files.length} source files, ${bins.length} built files, ${wordPatterns.length} private words: ${found.length ? `${found.length} FOUND` : "clean"}`);
process.exit(found.length ? 1 : 0);
