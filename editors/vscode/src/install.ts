// Installing just-shellcheck and ShellCheck from VS Code, and reporting
// whether linting works: the `justShellcheck.status` and
// `justShellcheck.install` commands of the just linter-plugin contract.

import { execFile } from "child_process";
import * as vscode from "vscode";
import {
  LinterStatus,
  PackageCommand,
  binstallArgs,
  installArgs,
  installChoices,
  linterStatus,
  parseBackend,
  prebuiltEmbedded,
  shellcheckCommands,
} from "./setup";

const README = "https://github.com/gregoryraymond/just-shellcheck/tree/main/editors/vscode#installing-just-shellcheck";

function config() {
  return vscode.workspace.getConfiguration("justShellcheck");
}

function exe(): string {
  return config().get<string>("executablePath", "just-shellcheck") || "just-shellcheck";
}

function run(cmd: string, args: string[]): Promise<{ ok: boolean; stdout: string }> {
  return new Promise((resolve) => {
    execFile(cmd, args, { timeout: 30_000 }, (err, stdout) => resolve({ ok: !err, stdout: stdout.toString() }));
  });
}

async function available(cmd: string): Promise<boolean> {
  return (await run(cmd, ["--version"])).ok;
}

/** Whether just-shellcheck is installed and can run ShellCheck. */
export async function status(): Promise<LinterStatus> {
  if (!(await available(exe()))) {
    return linterStatus(false, undefined);
  }
  const args = ["--print-backend"];
  const sc = config().get<string>("shellcheckPath", "");
  if (sc) {
    args.push("--shellcheck-path", sc);
  }
  const r = await run(exe(), args);
  return linterStatus(true, parseBackend(r.ok, r.stdout));
}

/** Run something in a terminal the user can watch; resolves with its exit code. */
async function runInTerminal(name: string, exec: vscode.ShellExecution | vscode.ProcessExecution): Promise<number | undefined> {
  const task = new vscode.Task({ type: "just-shellcheck-install" }, vscode.TaskScope.Global, name, "just-shellcheck", exec);
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, focus: true };
  const execution = await vscode.tasks.executeTask(task);
  return new Promise((resolve) => {
    const done = vscode.tasks.onDidEndTaskProcess((e) => {
      if (e.execution === execution) {
        done.dispose();
        resolve(e.exitCode);
      }
    });
  });
}

/**
 * Install whatever is missing, explaining the choices, and return the status
 * afterwards. `relint` runs once linting works.
 */
export async function install(relint: () => void): Promise<LinterStatus> {
  let s = await status();
  if (s.state === "missing") {
    await installJustShellcheck();
    s = await status();
  }
  if (s.state === "partial") {
    await installShellcheck();
    s = await status();
  }
  if (s.state === "ready") {
    relint();
    void vscode.window.showInformationMessage(`Shell linting is on: ${s.summary}.`);
  }
  return s;
}

async function installJustShellcheck(): Promise<void> {
  if (!(await available("cargo"))) {
    const open = "Open rustup.rs";
    const pick = await vscode.window.showErrorMessage(
      "just-shellcheck is installed with Rust's `cargo`, which was not found. Install Rust with rustup, then try again.",
      open,
    );
    if (pick === open) {
      void vscode.env.openExternal(vscode.Uri.parse("https://rustup.rs"));
    }
    return;
  }
  const [shellcheck, ghc, cabal, binstall] = await Promise.all([
    available("shellcheck"),
    available("ghc"),
    available("cabal"),
    available("cargo-binstall"),
  ]);
  const prebuilt = prebuiltEmbedded(process.platform, process.arch);
  const choices = installChoices({ shellcheck, ghc, cabal, binstall, prebuiltEmbedded: prebuilt });
  const learn = { label: "$(book) What is the difference?", detail: "Open the explanation.", embedded: undefined as boolean | undefined };
  const pick = await vscode.window.showQuickPick(
    [
      { ...choices[0], label: `$(zap) ${choices[0].label}`, description: "recommended" },
      { ...choices[1], label: `$(package) ${choices[1].label}` },
      learn,
    ],
    {
      title: "Install just-shellcheck",
      placeHolder: "just-shellcheck uses ShellCheck for the shell checks. How should it get ShellCheck?",
      ignoreFocusOut: true,
    },
  );
  if (!pick) {
    return;
  }
  if (pick.embedded === undefined) {
    void vscode.env.openExternal(vscode.Uri.parse(README));
    return;
  }
  let embedded = pick.embedded;
  const title = embedded ? "Install just-shellcheck (ShellCheck built in)" : "Install just-shellcheck";

  // A prebuilt binary from the GitHub release, when cargo-binstall is there
  // and the release has one for this system; otherwise, or if that fails,
  // build it with cargo.
  if (binstall && (!embedded || prebuilt)) {
    const code = await runInTerminal(`${title}: download`, new vscode.ProcessExecution("cargo", binstallArgs(embedded)));
    if (code === 0) {
      await checkInstalled();
      return;
    }
    const build = "Build It";
    const answer = await vscode.window.showWarningMessage(
      "No prebuilt just-shellcheck could be downloaded for this system (the terminal shows why). Build it from source with cargo instead?",
      build,
    );
    if (answer !== build) {
      return;
    }
  }

  if (embedded && !(ghc && cabal)) {
    const ghcup = "Open ghcup";
    const standard = "Use Standard Instead";
    const answer = await vscode.window.showWarningMessage(
      "Building ShellCheck in needs GHC and cabal, which were not found. Install them with ghcup (about 2-3 GB), then try again, or use the standard install.",
      { modal: true },
      ghcup,
      standard,
    );
    if (answer === ghcup) {
      void vscode.env.openExternal(vscode.Uri.parse("https://www.haskell.org/ghcup/"));
    }
    if (answer !== standard) {
      return;
    }
    embedded = false;
  }
  const code = await runInTerminal(
    embedded ? "Install just-shellcheck (ShellCheck built in)" : "Install just-shellcheck",
    new vscode.ProcessExecution("cargo", installArgs(embedded)),
  );
  if (code !== 0) {
    void vscode.window.showErrorMessage("Installing just-shellcheck failed; the terminal shows why.");
  } else {
    await checkInstalled();
  }
}

/** After an install: warn if just-shellcheck still cannot be found. */
async function checkInstalled(): Promise<void> {
  if (!(await available(exe()))) {
    void vscode.window.showWarningMessage(
      "just-shellcheck was installed, but VS Code cannot find it. Make sure cargo's bin directory (~/.cargo/bin) is on PATH, or set `justShellcheck.executablePath`, then restart VS Code.",
    );
  }
}

async function installShellcheck(): Promise<void> {
  let command: PackageCommand | undefined;
  for (const c of shellcheckCommands(process.platform)) {
    if (await available(c.tool)) {
      command = c;
      break;
    }
  }
  const other = "Other Ways";
  const why = "just-shellcheck needs the `shellcheck` program for its shell checks (its own just lints work without it).";
  if (!command) {
    const pick = await vscode.window.showWarningMessage(`${why} No supported package manager was found.`, other);
    if (pick === other) {
      void vscode.env.openExternal(vscode.Uri.parse("https://github.com/koalaman/shellcheck#installing"));
    }
    return;
  }
  const runIt = "Install";
  const copy = "Copy Command";
  const pick = await vscode.window.showInformationMessage(`${why} Install it with \`${command.command}\`?`, runIt, copy, other);
  if (pick === copy) {
    await vscode.env.clipboard.writeText(command.command);
  } else if (pick === other) {
    void vscode.env.openExternal(vscode.Uri.parse("https://github.com/koalaman/shellcheck#installing"));
  } else if (pick === runIt) {
    const code = await runInTerminal("Install ShellCheck", new vscode.ShellExecution(command.command));
    if (code !== 0) {
      void vscode.window.showErrorMessage("Installing ShellCheck failed; the terminal shows why.");
    } else if ((await status()).state !== "ready") {
      void vscode.window.showWarningMessage(
        "ShellCheck was installed, but just-shellcheck cannot find it yet. Restart VS Code so it picks up the new PATH, or set `justShellcheck.shellcheckPath`.",
      );
    }
  }
}
