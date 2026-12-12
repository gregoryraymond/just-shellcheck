import { test } from "node:test";
import * as assert from "node:assert/strict";
import { installArgs, installChoices, linterStatus, parseBackend, shellcheckCommands } from "../src/setup";

test("installArgs adds the embedded feature only when asked", () => {
  assert.deepEqual(installArgs(false), [
    "install",
    "--locked",
    "--git",
    "https://github.com/gregoryraymond/just-shellcheck",
    "just-shellcheck",
  ]);
  assert.deepEqual(installArgs(true).slice(-2), ["--features", "embedded"]);
});

test("parseBackend reads just-shellcheck --print-backend", () => {
  // Real output of the standard and embedded builds.
  assert.deepEqual(parseBackend(true, "process (shellcheck)\nShellCheck 0.9.0\n"), {
    ok: true,
    kind: "process",
    version: "ShellCheck 0.9.0",
  });
  assert.deepEqual(parseBackend(true, "embedded (linked ShellCheck library)\nShellCheck 0.10.0\n"), {
    ok: true,
    kind: "embedded",
    version: "ShellCheck 0.10.0",
  });
  // Standard build without shellcheck: exit 2, and only the first line.
  assert.equal(parseBackend(false, "process (shellcheck)\n").ok, false);
  assert.equal(parseBackend(false, "").ok, false);
});

test("shellcheckCommands knows each platform's package managers", () => {
  assert.equal(shellcheckCommands("darwin")[0].command, "brew install shellcheck");
  assert.equal(shellcheckCommands("win32")[0].command, "winget install --id koalaman.shellcheck --exact");
  assert.deepEqual(
    shellcheckCommands("linux").map((c) => c.tool),
    ["apt-get", "dnf", "pacman", "zypper", "apk", "brew"],
  );
  for (const p of ["darwin", "win32", "linux"]) {
    for (const c of shellcheckCommands(p)) {
      assert.ok(c.command.startsWith(c.tool) || c.command.startsWith(`sudo ${c.tool}`), c.command);
    }
  }
});

test("installChoices spell out the cost of each way", () => {
  const [standard, embedded] = installChoices({ shellcheck: false, ghc: true, cabal: false });
  assert.equal(standard.embedded, false);
  assert.match(standard.detail, /not installed yet/);
  assert.equal(embedded.embedded, true);
  assert.match(embedded.detail, /2-3 GB/);
  assert.match(embedded.detail, /10-30 minutes/);
  assert.match(embedded.detail, /Not found: cabal\./);
  assert.match(installChoices({ shellcheck: true, ghc: true, cabal: true })[1].detail, /GHC and cabal: found\./);
});

test("linterStatus reports the three states", () => {
  assert.equal(linterStatus(false, undefined).state, "missing");
  assert.equal(linterStatus(true, { ok: false, kind: "process" }).installLabel, "Install ShellCheck");
  assert.deepEqual(linterStatus(true, { ok: true, kind: "embedded", version: "ShellCheck 0.10.0" }), {
    state: "ready",
    summary: "ShellCheck 0.10.0 (built in)",
    version: "ShellCheck 0.10.0",
  });
});
