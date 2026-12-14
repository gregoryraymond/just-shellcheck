// Getting just-shellcheck and ShellCheck installed: the pure parts (no VS
// Code APIs), so they can be tested with plain Node.

const REPO = "https://github.com/gregoryraymond/just-shellcheck";

/** `cargo install` arguments for just-shellcheck, optionally with ShellCheck built in. */
export function installArgs(embedded: boolean): string[] {
  const args = ["install", "--locked", "--git", REPO, "just-shellcheck"];
  return embedded ? [...args, "--features", "embedded"] : args;
}

/**
 * `cargo binstall` arguments: download the prebuilt binary from the GitHub
 * release (see [package.metadata.binstall] in Cargo.toml), from nowhere else
 * (no third-party binaries, no compiling: the caller falls back to
 * `cargo install` itself, which keeps the embedded feature).
 */
export function binstallArgs(embedded: boolean): string[] {
  const args = ["binstall", "--no-confirm", "--disable-strategies", "quick-install,compile", "--git", REPO, "just-shellcheck"];
  return embedded
    ? [...args, "--pkg-url", "{ repo }/releases/download/v{ version }/{ name }-embedded-{ target }{ archive-suffix }"]
    : args;
}

/** Whether releases carry a build with ShellCheck built in for this system. */
export function prebuiltEmbedded(platform: string, arch: string): boolean {
  return (platform === "linux" && (arch === "x64" || arch === "arm64")) || (platform === "darwin" && arch === "arm64");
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

export function installChoices(found: {
  shellcheck: boolean;
  ghc: boolean;
  cabal: boolean;
  /** cargo-binstall is installed. */
  binstall?: boolean;
  /** A prebuilt build with ShellCheck built in exists for this system. */
  prebuiltEmbedded?: boolean;
}): InstallChoice[] {
  const missing = [found.ghc ? "" : "GHC", found.cabal ? "" : "cabal"].filter(Boolean).join(" and ");
  const shellcheck = found.shellcheck
    ? "already installed."
    : "not installed yet; you will be offered your package manager's command next.";
  const build =
    "the build needs GHC and cabal (about 2-3 GB, from ghcup) and compiles ShellCheck and about 40 Haskell packages: " +
    "10-30 minutes the first time. " +
    (missing ? `Not found: ${missing}.` : "GHC and cabal: found.");
  return [
    {
      embedded: false,
      label: "Standard: use the shellcheck program",
      detail: found.binstall
        ? `Downloads the prebuilt binary from the GitHub release with cargo-binstall: seconds. Runs the \`shellcheck\` program for its checks: ${shellcheck}`
        : `A few minutes with cargo (with cargo-binstall installed, a download of seconds instead). Runs the \`shellcheck\` program for its checks: ${shellcheck}`,
    },
    {
      embedded: true,
      label: "ShellCheck built in (embedded feature)",
      detail:
        found.binstall && found.prebuiltEmbedded
          ? "Downloads the prebuilt binary with ShellCheck built in from the GitHub release with cargo-binstall (about 20 MB): nothing else to install, now or later."
          : "Nothing else to install afterwards, but " +
            build +
            (found.prebuiltEmbedded ? " (With cargo-binstall installed, a prebuilt download instead.)" : ""),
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
