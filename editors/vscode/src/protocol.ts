// The JSON just-shellcheck prints with `--format json`, and helpers that do
// not depend on the VS Code API (so they can be unit-tested with plain Node).

export type Level = "error" | "warning" | "info" | "style";

/** 1-based positions; end column exclusive. Columns count characters. */
export interface Replacement {
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  replacement: string;
}

export interface Suppress {
  /** 1-based line above which a directive silences this diagnostic. */
  line: number;
  /** 1-based line above which a directive silences the whole recipe. */
  recipeLine?: number;
  indent: string;
  /** `@` for linewise recipes, so just does not echo the comment. */
  prefix: string;
}

export interface JsDiagnostic {
  file: string;
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
  level: Level;
  /** `SC2086` or `JS001`. */
  code: string;
  /** Lint name, for just-shellcheck's own lints. */
  name?: string;
  /** Lint group, for just-shellcheck's own lints ("suggestion", ...). */
  group?: string;
  message: string;
  help?: string;
  recipe?: string;
  fix?: Replacement[];
  /** Whether `fix` keeps the behaviour. `--fix` applies only machine-applicable fixes. */
  applicability?: Applicability;
  suppress?: Suppress;
  url: string;
}

export type Applicability = "machine-applicable" | "maybe-incorrect";

/** A fix that can be applied without review (as `--fix` does). */
export function isSafeFix(d: JsDiagnostic): boolean {
  return !!d.fix?.length && d.applicability !== "maybe-incorrect";
}

/** Quick-fix title; fixes that can change behaviour say so. */
export function fixTitle(d: JsDiagnostic): string {
  const what = d.help ? d.help : `apply the fix for ${d.code}`;
  return d.applicability === "maybe-incorrect" ? `Fix (review: may change behaviour): ${what}` : `Fix: ${what}`;
}

function overlaps(a: Replacement[], b: Replacement[]): boolean {
  const key = (r: Replacement, end: boolean) => (end ? r.endLine * 1e6 + r.endColumn : r.line * 1e6 + r.column);
  return a.some((x) => b.some((y) => key(x, false) <= key(y, true) && key(y, false) <= key(x, true)));
}

/**
 * The fixes "fix all" applies, like `--fix`: safe ones only, just-shellcheck's
 * own first, skipping any that overlap (or touch) one already taken.
 */
export function selectFixes(diags: JsDiagnostic[]): Replacement[][] {
  // Suggestions (like adding a lint recipe) are only applied when picked.
  const candidates = diags
    .filter((d) => isSafeFix(d) && d.group !== "suggestion").sort((a, b) => Number(!a.name) - Number(!b.name));
  const taken: Replacement[][] = [];
  for (const d of candidates) {
    if (!taken.some((t) => overlaps(t, d.fix!))) {
      taken.push(d.fix!);
    }
  }
  return taken;
}

export interface Settings {
  shellcheckPath: string;
  severity: Level;
  exclude: string[];
  enableOptionalChecks: string[];
  lints: Record<string, string>;
  extraArgs: string[];
}

/** Command-line arguments to lint text given on stdin as `file`. */
export function buildArgs(file: string, s: Settings): string[] {
  const args = ["--format", "json", "--color", "never", "--no-scripts", "--stdin-filename", file];
  args.push("--severity", s.severity);
  if (s.shellcheckPath) {
    args.push("--shellcheck-path", s.shellcheckPath);
  }
  if (s.exclude.length) {
    args.push("--exclude", s.exclude.join(","));
  }
  if (s.enableOptionalChecks.length) {
    args.push("--enable", s.enableOptionalChecks.join(","));
  }
  for (const [lint, level] of Object.entries(s.lints)) {
    const flag = { allow: "--allow", warn: "--warn", deny: "--deny" }[level];
    if (flag) {
      args.push(flag, lint);
    }
  }
  args.push(...s.extraArgs, "-");
  return args;
}

/** Parse just-shellcheck's JSON output. */
export function parseOutput(stdout: string): JsDiagnostic[] {
  const parsed: unknown = JSON.parse(stdout);
  if (!Array.isArray(parsed)) {
    throw new Error("unexpected output from just-shellcheck");
  }
  return parsed as JsDiagnostic[];
}

/** Is this a file name just reads as a justfile? */
export function isJustfileName(fileName: string): boolean {
  const base = fileName.split(/[\\/]/).pop() ?? "";
  return /^\.?justfile$/i.test(base) || base.endsWith(".just");
}

/** Code-point column (1-based) to a UTF-16 offset (0-based) within `lineText`. */
export function toUtf16(lineText: string, column: number): number {
  let offset = 0;
  let col = 1;
  for (const ch of lineText) {
    if (col >= column) {
      return offset;
    }
    offset += ch.length;
    col++;
  }
  return offset;
}

/** The comment that silences `d` (without the newline). */
export function disableComment(d: JsDiagnostic): string {
  if (d.code.startsWith("SC")) {
    return `# shellcheck disable=${d.code}`;
  }
  return `# just-shellcheck: allow(${d.name ?? d.code})`;
}

/** Text to insert at the start of a line to silence `d` for the next command or the whole recipe. */
export function disableLineText(d: JsDiagnostic): string {
  const s = d.suppress!;
  return `${s.indent}${s.prefix}${disableComment(d)}\n`;
}
