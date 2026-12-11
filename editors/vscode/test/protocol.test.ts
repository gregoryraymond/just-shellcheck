import { strict as assert } from "assert";
import { execFileSync } from "child_process";
import * as path from "path";
import { test } from "node:test";
import { JsDiagnostic, buildArgs, disableLineText, isJustfileName, parseOutput, toUtf16 } from "../src/protocol";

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
      shellcheckPath: "", severity: "style", exclude: [], enableOptionalChecks: [], lints: {}, extraArgs: [],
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
  assert.ok(diags.every((d) => d.file === file));
});
