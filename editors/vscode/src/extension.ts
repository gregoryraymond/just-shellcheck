import { ChildProcess, spawn } from "child_process";
import * as path from "path";
import * as vscode from "vscode";
import {
  JsDiagnostic,
  Level,
  Replacement,
  Settings,
  buildArgs,
  disableComment,
  disableLineText,
  fixTitle,
  isJustfileName,
  isSafeFix,
  parseOutput,
  selectFixes,
  toUtf16,
} from "./protocol";
import { install, status } from "./install";

const SOURCE = "just-shellcheck";

let collection: vscode.DiagnosticCollection;
let output: vscode.OutputChannel;
/** The just-shellcheck diagnostic behind each VS Code diagnostic. */
const origins = new WeakMap<vscode.Diagnostic, JsDiagnostic>();
const running = new Map<string, ChildProcess>();
const timers = new Map<string, NodeJS.Timeout>();
let reportedFailure = false;

function config() {
  return vscode.workspace.getConfiguration("justShellcheck");
}

function settings(): Settings {
  const c = config();
  return {
    shellcheckPath: c.get<string>("shellcheckPath", ""),
    severity: c.get<Level>("severity", "style"),
    exclude: c.get<string[]>("exclude", []),
    enableOptionalChecks: c.get<string[]>("enableOptionalChecks", []),
    lints: c.get<Record<string, string>>("lints", {}),
    extraArgs: c.get<string[]>("extraArgs", []),
  };
}

function isJustfile(doc: vscode.TextDocument): boolean {
  return doc.languageId === "just" || (doc.uri.scheme === "file" && isJustfileName(doc.fileName));
}

function severity(level: Level): vscode.DiagnosticSeverity {
  switch (level) {
    case "error":
      return vscode.DiagnosticSeverity.Error;
    case "warning":
      return vscode.DiagnosticSeverity.Warning;
    case "info":
      return vscode.DiagnosticSeverity.Information;
    default:
      return vscode.DiagnosticSeverity.Hint;
  }
}

function position(doc: vscode.TextDocument, line: number, column: number): vscode.Position {
  const l = Math.min(Math.max(line - 1, 0), doc.lineCount - 1);
  return new vscode.Position(l, toUtf16(doc.lineAt(l).text, column));
}

function range(doc: vscode.TextDocument, r: { line: number; column: number; endLine: number; endColumn: number }) {
  return new vscode.Range(position(doc, r.line, r.column), position(doc, r.endLine, r.endColumn));
}

function toDiagnostic(doc: vscode.TextDocument, d: JsDiagnostic): vscode.Diagnostic {
  const message = d.help ? `${d.message}\nhelp: ${d.help}` : d.message;
  const diag = new vscode.Diagnostic(range(doc, d), message, severity(d.level));
  diag.source = d.code.startsWith("SC") ? "shellcheck" : SOURCE;
  diag.code = { value: d.name ? `${d.code} ${d.name}` : d.code, target: vscode.Uri.parse(d.url) };
  origins.set(diag, d);
  return diag;
}

function samePath(a: string, b: string): boolean {
  const norm = (p: string) => {
    const r = path.resolve(p);
    return process.platform === "win32" || process.platform === "darwin" ? r.toLowerCase() : r;
  };
  return norm(a) === norm(b);
}

function cwdFor(doc: vscode.TextDocument): string | undefined {
  if (doc.uri.scheme === "file") {
    return path.dirname(doc.fileName);
  }
  return vscode.workspace.getWorkspaceFolder(doc.uri)?.uri.fsPath;
}

function reportFailure(message: string) {
  output.appendLine(message);
  if (reportedFailure) {
    return;
  }
  reportedFailure = true;
  void vscode.window
    .showErrorMessage(`just-shellcheck: ${message}`, "Open Settings", "Show Output")
    .then((choice) => {
      if (choice === "Open Settings") {
        void vscode.commands.executeCommand("workbench.action.openSettings", "justShellcheck");
      } else if (choice === "Show Output") {
        output.show();
      }
    });
}

/** Run just-shellcheck on the document's current text. */
function lint(doc: vscode.TextDocument): Promise<void> {
  const key = doc.uri.toString();
  running.get(key)?.kill();
  if (!config().get<boolean>("enable", true) || !isJustfile(doc)) {
    collection.delete(doc.uri);
    return Promise.resolve();
  }
  const exe = config().get<string>("executablePath", "just-shellcheck") || "just-shellcheck";
  const file = doc.uri.scheme === "file" ? doc.fileName : path.join(cwdFor(doc) ?? process.cwd(), "justfile");
  const args = buildArgs(file, settings());
  const version = doc.version;

  return new Promise((resolve) => {
    let stdout = "";
    let stderr = "";
    const child = spawn(exe, args, { cwd: cwdFor(doc), shell: false });
    running.set(key, child);
    child.stdout.on("data", (b: Buffer) => (stdout += b.toString("utf8")));
    child.stderr.on("data", (b: Buffer) => (stderr += b.toString("utf8")));
    child.on("error", (err: NodeJS.ErrnoException) => {
      running.delete(key);
      if (err.code === "ENOENT") {
        reportFailure(
          `could not find \`${exe}\`. Run "just-shellcheck: Install just-shellcheck and ShellCheck", or set justShellcheck.executablePath.`,
        );
      } else {
        reportFailure(`could not run ${exe}: ${err.message}`);
      }
      resolve();
    });
    child.on("close", (code, signal) => {
      if (running.get(key) === child) {
        running.delete(key);
      }
      if (signal) {
        // Killed because a newer run started.
        resolve();
        return;
      }
      if (stderr.trim()) {
        output.appendLine(stderr.trim());
      }
      if (code !== 0 && code !== 1) {
        reportFailure(stderr.trim() || `${exe} exited with code ${code}`);
        resolve();
        return;
      }
      if (doc.version !== version && config().get("run") === "onType") {
        // Stale result; a newer run is scheduled.
        resolve();
        return;
      }
      try {
        const diags = parseOutput(stdout).filter((d) => samePath(d.file, file));
        collection.set(
          doc.uri,
          diags.map((d) => toDiagnostic(doc, d)),
        );
        reportedFailure = false;
      } catch (e) {
        reportFailure(`could not read the output of ${exe}: ${(e as Error).message}`);
      }
      resolve();
    });
    child.stdin.on("error", () => {
      /* the process exited early; reported on close */
    });
    child.stdin.end(doc.getText(), "utf8");
  });
}

function schedule(doc: vscode.TextDocument) {
  const key = doc.uri.toString();
  clearTimeout(timers.get(key));
  const delay = config().get<number>("debounceMs", 300);
  timers.set(
    key,
    setTimeout(() => {
      timers.delete(key);
      void lint(doc);
    }, delay),
  );
}

function fixEdit(doc: vscode.TextDocument, fix: Replacement[], edit: vscode.WorkspaceEdit) {
  for (const r of fix) {
    edit.replace(doc.uri, range(doc, r), r.replacement);
  }
}

/** One edit with every safe, non-overlapping fix in the document. */
function fixAllEdit(doc: vscode.TextDocument): vscode.WorkspaceEdit | undefined {
  const diags = (collection.get(doc.uri) ?? []).map((d) => origins.get(d)).filter((d): d is JsDiagnostic => !!d);
  const taken = selectFixes(diags);
  if (!taken.length) {
    return undefined;
  }
  const edit = new vscode.WorkspaceEdit();
  for (const fix of taken) {
    fixEdit(doc, fix, edit);
  }
  return edit;
}

class Actions implements vscode.CodeActionProvider {
  static readonly kinds = [vscode.CodeActionKind.QuickFix, vscode.CodeActionKind.SourceFixAll.append("justShellcheck")];

  provideCodeActions(
    doc: vscode.TextDocument,
    _range: vscode.Range,
    context: vscode.CodeActionContext,
  ): vscode.CodeAction[] {
    const actions: vscode.CodeAction[] = [];
    const fixAllKind = Actions.kinds[1];
    if (context.only?.contains(fixAllKind) || context.only?.contains(vscode.CodeActionKind.SourceFixAll)) {
      const edit = fixAllEdit(doc);
      if (edit) {
        const a = new vscode.CodeAction("Apply all safe just-shellcheck fixes", fixAllKind);
        a.edit = edit;
        actions.push(a);
      }
      return actions;
    }
    for (const diag of context.diagnostics) {
      const d = origins.get(diag);
      if (!d) {
        continue;
      }
      if (d.fix?.length) {
        const a = new vscode.CodeAction(fixTitle(d), vscode.CodeActionKind.QuickFix);
        a.edit = new vscode.WorkspaceEdit();
        fixEdit(doc, d.fix, a.edit);
        a.diagnostics = [diag];
        // Never auto-apply (e.g. on save) a fix that can change behaviour, or
        // a suggestion such as adding a recipe.
        a.isPreferred = isSafeFix(d) && d.group !== "suggestion";
        actions.push(a);
      }
      if (d.suppress) {
        const label = d.name ?? d.code;
        const line = new vscode.CodeAction(`Disable ${label} for this line`, vscode.CodeActionKind.QuickFix);
        line.edit = new vscode.WorkspaceEdit();
        line.edit.insert(doc.uri, new vscode.Position(d.suppress.line - 1, 0), disableLineText(d));
        line.diagnostics = [diag];
        actions.push(line);
        if (d.suppress.recipeLine && d.recipe) {
          const recipe = new vscode.CodeAction(
            `Disable ${label} for recipe \`${d.recipe}\``,
            vscode.CodeActionKind.QuickFix,
          );
          recipe.edit = new vscode.WorkspaceEdit();
          recipe.edit.insert(doc.uri, new vscode.Position(d.suppress.recipeLine - 1, 0), disableLineText(d));
          recipe.diagnostics = [diag];
          actions.push(recipe);
        }
      }
      const file = new vscode.CodeAction(`Disable ${d.name ?? d.code} for this file`, vscode.CodeActionKind.QuickFix);
      file.edit = new vscode.WorkspaceEdit();
      // A comment followed by a blank line at the top applies to the whole file.
      file.edit.insert(doc.uri, new vscode.Position(0, 0), `${disableComment(d)}\n\n`);
      file.diagnostics = [diag];
      actions.push(file);
    }
    return actions;
  }
}

async function lintWorkspace() {
  const files = await vscode.workspace.findFiles("**/{justfile,Justfile,JUSTFILE,.justfile,*.just}", "**/node_modules/**");
  await vscode.window.withProgress(
    { location: vscode.ProgressLocation.Window, title: "just-shellcheck" },
    async () => {
      for (const uri of files) {
        await lint(await vscode.workspace.openTextDocument(uri));
      }
    },
  );
  void vscode.window.showInformationMessage(`just-shellcheck: linted ${files.length} justfile(s).`);
}

export function activate(context: vscode.ExtensionContext) {
  collection = vscode.languages.createDiagnosticCollection(SOURCE);
  output = vscode.window.createOutputChannel("just-shellcheck");
  const onType = () => config().get("run", "onType") === "onType";

  context.subscriptions.push(
    collection,
    output,
    vscode.workspace.onDidOpenTextDocument((d) => void lint(d)),
    vscode.workspace.onDidSaveTextDocument((d) => void lint(d)),
    vscode.workspace.onDidChangeTextDocument((e) => {
      if (onType() && isJustfile(e.document) && e.contentChanges.length) {
        schedule(e.document);
      }
    }),
    vscode.workspace.onDidCloseTextDocument((d) => {
      collection.delete(d.uri);
      running.get(d.uri.toString())?.kill();
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("justShellcheck")) {
        reportedFailure = false;
        collection.clear();
        vscode.workspace.textDocuments.forEach((d) => void lint(d));
      }
    }),
    // One registration: a justfile matching both the language and a pattern
    // must not get every action twice.
    vscode.languages.registerCodeActionsProvider(
      [
        { language: "just" },
        { scheme: "file", pattern: "**/{justfile,Justfile,JUSTFILE,.justfile}" },
        { scheme: "file", pattern: "**/*.just" },
      ],
      new Actions(),
      { providedCodeActionKinds: Actions.kinds },
    ),
    // `uri` lets hosts such as just-lint lint a document shown in their own view.
    vscode.commands.registerCommand("justShellcheck.lint", async (uri?: vscode.Uri) => {
      const doc = uri
        ? vscode.workspace.textDocuments.find((d) => d.uri.toString() === uri.toString()) ??
          (await vscode.workspace.openTextDocument(uri))
        : vscode.window.activeTextEditor?.document;
      if (doc) {
        await lint(doc);
      }
    }),
    // The just linter-plugin contract (see README): status and install.
    vscode.commands.registerCommand("justShellcheck.status", () => status()),
    vscode.commands.registerCommand("justShellcheck.install", () =>
      install(() => {
        reportedFailure = false;
        vscode.workspace.textDocuments.forEach((d) => void lint(d));
      }),
    ),
    vscode.commands.registerCommand("justShellcheck.lintWorkspace", lintWorkspace),
    vscode.commands.registerCommand("justShellcheck.fixAll", async () => {
      const doc = vscode.window.activeTextEditor?.document;
      if (!doc) {
        return;
      }
      await lint(doc);
      const edit = fixAllEdit(doc);
      if (edit) {
        await vscode.workspace.applyEdit(edit);
      }
    }),
    vscode.commands.registerCommand("justShellcheck.showOutput", () => output.show()),
  );

  vscode.workspace.textDocuments.forEach((d) => void lint(d));
}

export function deactivate() {
  for (const child of running.values()) {
    child.kill();
  }
  for (const t of timers.values()) {
    clearTimeout(t);
  }
}
