// Getting just-shellcheck and ShellCheck installed: the pure parts (no VS
// Code APIs), so they can be tested with plain Node.

/** `cargo install` arguments for just-shellcheck, optionally with ShellCheck built in. */
export function installArgs(embedded: boolean): string[] {
  const args = ["install", "--locked", "--git", "https://github.com/gregoryraymond/just-shellcheck", "just-shellcheck"];
  return embedded ? [...args, "--features", "embedded"] : args;
}

/** What `just-shellcheck --print-backend` reported. */
export interface Backend {
  /** ShellCheck can be run: linting is complete. */
  ok: boolean;
  /** "process" (the shellcheck program) or "embedded" (built in). */
  kind?: "process" | "embedded";
  /** "ShellCheck 0.10.0". */
  version?: string;
}

export function parseBackend(ok: boolean, stdout: string): Backend {
  const lines = stdout.split(/\r?\n/).map((l) => l.trim());
  const kind = lines[0]?.startsWith("embedded") ? "embedded" : lines[0]?.startsWith("process") ? "process" : undefined;
  const version = lines.find((l) => /^ShellCheck\s/.test(l));
  return { ok: ok && !!version, kind, version };
}

/** A way to install the `shellcheck` program with the system's package manager. */
export interface PackageCommand {
  /** The package manager's own executable, to check it is there. */
  tool: string;
  /** The full command line to run in a terminal. */
  command: string;
}

/** Package-manager commands that install ShellCheck on `platform`, most likely first. */
export function shellcheckCommands(platform: string): PackageCommand[] {
  switch (platform) {
    case "darwin":
      return [
        { tool: "brew", command: "brew install shellcheck" },
        { tool: "port", command: "sudo port install shellcheck" },
      ];
    case "win32":
      return [
        { tool: "winget", command: "winget install --id koalaman.shellcheck --exact" },
        { tool: "scoop", command: "scoop install shellcheck" },
        { tool: "choco", command: "choco install shellcheck" },
      ];
    default:
      return [
        { tool: "apt-get", command: "sudo apt-get install -y shellcheck" },
        { tool: "dnf", command: "sudo dnf install -y ShellCheck" },
        { tool: "pacman", command: "sudo pacman -S --needed shellcheck" },
        { tool: "zypper", command: "sudo zypper install -y ShellCheck" },
        { tool: "apk", command: "sudo apk add shellcheck" },
        { tool: "brew", command: "brew install shellcheck" },
      ];
  }
}

/** The two ways to install just-shellcheck, and what each costs. */
export interface InstallChoice {
  embedded: boolean;
  label: string;
  detail: string;
}

export function installChoices(found: { shellcheck: boolean; ghc: boolean; cabal: boolean }): InstallChoice[] {
  const missing = [found.ghc ? "" : "GHC", found.cabal ? "" : "cabal"].filter(Boolean).join(" and ");
  return [
    {
      embedded: false,
      label: "Standard: use the shellcheck program",
      detail:
        "A few minutes with cargo. Runs the `shellcheck` program for its checks: " +
        (found.shellcheck ? "already installed." : "not installed yet; you will be offered your package manager's command next."),
    },
    {
      embedded: true,
      label: "ShellCheck built in (embedded feature)",
      detail:
        "Nothing else to install afterwards, but the build needs GHC and cabal (about 2-3 GB, from ghcup) and compiles " +
        "ShellCheck and about 40 Haskell packages: 10-30 minutes the first time. Tested on Linux. " +
        (missing ? `Not found: ${missing}.` : "GHC and cabal: found."),
    },
  ];
}

/**
 * What just-lint (and other hosts) get from `justShellcheck.status`: the
 * linter-plugin status every just linter extension reports.
 */
export interface LinterStatus {
  /** ready: linting works; partial: some checks are missing; missing: not installed. */
  state: "ready" | "partial" | "missing";
  /** One line for the user. */
  summary: string;
  version?: string;
  /** What `install` would do now, as a button label. */
  installLabel?: string;
}

export function linterStatus(installed: boolean, backend: Backend | undefined): LinterStatus {
  if (!installed) {
    return { state: "missing", summary: "just-shellcheck is not installed", installLabel: "Install just-shellcheck" };
  }
  if (!backend?.ok) {
    return {
      state: "partial",
      summary: "ShellCheck not found: only just-shellcheck's own lints run",
      installLabel: "Install ShellCheck",
    };
  }
  const how = backend.kind === "embedded" ? "built in" : "the shellcheck program";
  return { state: "ready", summary: `${backend.version} (${how})`, version: backend.version };
}
