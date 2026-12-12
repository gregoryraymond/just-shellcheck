import { strict as assert } from "assert";
import { execFileSync } from "child_process";
import * as path from "path";
import { test } from "node:test";
import {
  JsDiagnostic,
  Replacement,
  buildArgs,
  disableLineText,
  fixTitle,
  isJustfileName,
  isSafeFix,
  parseOutput,
  selectFixes,
  toUtf16,
} from "../src/protocol";

test("recognises justfile names", () => {
  for (const name of ["justfile", "/a/Justfile", "C:\\x\\.justfile", "tools.just", "JUSTFILE"]) {
    assert.ok(isJustfileName(name), name);
  }
  for (const name of ["justfile.bak", "notjustfile", "x.sh"]) {
    assert.ok(!isJustfileName(name), name);
  }
});

test("builds arguments", () => {
  const args = buildArgs("/w/justfile", {
    shellcheckPath: "",
    severity: "warning",
    exclude: ["SC2086", "noisy-echo"],
    enableOptionalChecks: [],
    lints: { pedantic: "warn", "line-state-lost": "deny", bogus: "nope" },
    extraArgs: ["--no-imports"],
  });
  assert.deepEqual(args, [
    "--format", "json", "--color", "never", "--no-scripts", "--stdin-filename", "/w/justfile",
    "--severity", "warning", "--exclude", "SC2086,noisy-echo",
    "--warn", "pedantic", "--deny", "line-state-lost", "--no-imports", "-",
  ]);
});

test("converts code-point columns to UTF-16", () => {
  assert.equal(toUtf16("abc", 2), 1);
  assert.equal(toUtf16("😀 $x", 3), 3);
  assert.equal(toUtf16("ab", 10), 2);
});

test("suppression comment text", () => {
  const d = {
    code: "SC2086",
    suppress: { line: 3, indent: "    ", prefix: "@" },
  } as JsDiagnostic;
  assert.equal(disableLineText(d), "    @# shellcheck disable=SC2086\n");
  const j = { code: "JS004", name: "noisy-echo", suppress: { line: 3, indent: "\t", prefix: "" } } as JsDiagnostic;
  assert.equal(disableLineText(j), "\t# just-shellcheck: allow(noisy-echo)\n");
});

// End to end against the CLI, when it has been built (`cargo build`).
const exe = path.resolve(__dirname, "../../../../target/debug/just-shellcheck");
test("parses real CLI output", { skip: !require("fs").existsSync(exe) }, () => {
  const file = path.resolve(__dirname, "../../../../tests/fixtures/demo.just");
  const src = require("fs").readFileSync(file, "utf8");
  let out = "";
  try {
    out = execFileSync(exe, buildArgs(file, {
      shellcheckPath: "", severity: "style", exclude: [], enableOptionalChecks: [], lints: { pedantic: "warn" }, extraArgs: [],
    }), { input: src }).toString();
  } catch (e) {
    out = (e as { stdout: Buffer }).stdout.toString(); // exit 1: findings
  }
  const diags = parseOutput(out);
  assert.ok(diags.length > 5);
  const js001 = diags.find((d) => d.code === "JS001")!;
  assert.equal(js001.name, "line-state-lost");
  assert.equal(js001.line, 8);
  assert.ok(js001.fix && js001.fix.length === 1);
  assert.equal(js001.applicability, "machine-applicable");
  const js003 = diags.find((d) => d.code === "JS003")!;
  assert.equal(js003.applicability, "maybe-incorrect");
  assert.ok(!selectFixes(diags).includes(js003.fix!), "fix all skips maybe-incorrect fixes");
  assert.ok(selectFixes(diags).includes(js001.fix!));
  assert.ok(diags.every((d) => d.file === file));
});

function diag(code: string, fix: Replacement[], extra: Partial<JsDiagnostic> = {}): JsDiagnostic {
  return { file: "justfile", line: 1, column: 1, endLine: 1, endColumn: 2, level: "warning", code, message: "", url: "", fix, ...extra };
}

const at = (line: number, column: number, endColumn: number, replacement = "x"): Replacement => ({
  line, column, endLine: line, endColumn, replacement,
});

test("fix all takes safe, non-overlapping fixes, own lints first", () => {
  const sc = diag("SC2086", [at(2, 5, 9)]);
  const own = diag("JS003", [at(2, 7, 12)], { name: "x" });
  const unsafe = diag("JS012", [at(3, 1, 4)], { name: "y", applicability: "maybe-incorrect" });
  const touching = diag("SC2046", [at(2, 12, 14)]);
  const apart = diag("SC2006", [at(4, 1, 2)], { applicability: "machine-applicable" });
  const taken = selectFixes([sc, own, unsafe, touching, apart]);
  assert.deepEqual(taken, [own.fix, apart.fix]);
});

test("fix all leaves suggestions to be picked one at a time", () => {
  const suggestion = diag("JS024", [at(9, 1, 1, "\nlint-justfile:\n")], { name: "missing-lint-recipe", group: "suggestion" });
  const fix = diag("JS001", [at(2, 1, 3)], { name: "line-state-lost", group: "correctness" });
  assert.deepEqual(selectFixes([suggestion, fix]), [fix.fix]);
});

test("fix titles flag fixes that may change behaviour", () => {
  assert.equal(fixTitle(diag("JS001", [at(1, 1, 2)], { help: "join the lines" })), "Fix: join the lines");
  assert.equal(
    fixTitle(diag("JS012", [at(1, 1, 2)], { help: "use `{{file_name(f)}}`", applicability: "maybe-incorrect" })),
    "Fix (review: may change behaviour): use `{{file_name(f)}}`",
  );
  assert.equal(fixTitle(diag("SC2086", [at(1, 1, 2)])), "Fix: apply the fix for SC2086");
  assert.ok(isSafeFix(diag("SC2086", [at(1, 1, 2)])));
  assert.ok(!isSafeFix(diag("SC2086", [])));
  assert.ok(!isSafeFix(diag("JS012", [at(1, 1, 2)], { applicability: "maybe-incorrect" })));
});
