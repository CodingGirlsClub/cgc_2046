import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import * as ts from "typescript";
import { describe, expect, it } from "vitest";

const HERE = dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = resolve(HERE, "../..");
const SCAN_DIRS = ["app", "components", "lib"] as const;
const CANONICAL_SHARED_FILE = "lib/graphql/shared.ts";
const SHARED_TYPE_NAMES = new Set(["MutationError", "MutationResult"]);

interface SharedTypeViolation {
  file: string;
  line: number;
  kind: "interface" | "type";
  name: string;
}

function isScannedSourceFile(relPath: string): boolean {
  if (!relPath.endsWith(".ts") && !relPath.endsWith(".tsx")) return false;
  if (relPath.endsWith(".test.ts") || relPath.endsWith(".test.tsx")) return false;
  if (relPath === CANONICAL_SHARED_FILE) return false;
  return true;
}

function collectSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === ".next") continue;
    const fullPath = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      collectSourceFiles(fullPath, out);
      continue;
    }
    const relPath = relative(WEB_ROOT, fullPath).replaceAll("\\", "/");
    if (isScannedSourceFile(relPath)) {
      out.push(fullPath);
    }
  }
  return out;
}

function findDuplicateSharedTypeDeclarations(
  filePath: string,
  source: string,
): SharedTypeViolation[] {
  const kind = filePath.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const sourceFile = ts.createSourceFile(filePath, source, ts.ScriptTarget.Latest, false, kind);
  const violations: SharedTypeViolation[] = [];

  const visit = (node: ts.Node): void => {
    if (ts.isInterfaceDeclaration(node) && SHARED_TYPE_NAMES.has(node.name.text)) {
      const { line } = sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile));
      violations.push({
        file: filePath,
        line: line + 1,
        kind: "interface",
        name: node.name.text,
      });
    } else if (ts.isTypeAliasDeclaration(node) && SHARED_TYPE_NAMES.has(node.name.text)) {
      const { line } = sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile));
      violations.push({
        file: filePath,
        line: line + 1,
        kind: "type",
        name: node.name.text,
      });
    }
    ts.forEachChild(node, visit);
  };

  visit(sourceFile);
  return violations;
}

describe("GraphQL shared type conventions (single source in web/lib/graphql/shared.ts)", () => {
  it("canonical source web/lib/graphql/shared.ts declares both MutationError and MutationResult", () => {
    const canonicalPath = resolve(WEB_ROOT, CANONICAL_SHARED_FILE);
    const declared = findDuplicateSharedTypeDeclarations(
      CANONICAL_SHARED_FILE,
      readFileSync(canonicalPath, "utf8"),
    );

    expect(declared.map((d) => d.name).sort()).toEqual(["MutationError", "MutationResult"]);
  });

  it("no duplicate local MutationError or MutationResult declarations exist under app/, components/, or lib/", () => {
    const files = SCAN_DIRS.flatMap((dir) => collectSourceFiles(resolve(WEB_ROOT, dir)));
    expect(files.length).toBeGreaterThan(0);

    const violations = files.flatMap((fullPath) => {
      const relPath = relative(WEB_ROOT, fullPath).replaceAll("\\", "/");
      return findDuplicateSharedTypeDeclarations(relPath, readFileSync(fullPath, "utf8"));
    });

    const message = [
      "Duplicate local declarations of MutationError/MutationResult are forbidden.",
      "Import them from web/lib/graphql/shared.ts (\"@/lib/graphql/shared\") instead of redefining locally:",
      ...violations.map((v) => `  - web/${v.file}:${v.line} (${v.kind} ${v.name})`),
    ].join("\n");

    expect(violations, message).toEqual([]);
  });

  it("scanner detects exported and non-exported local declarations while ignoring imports, re-exports, comments, and strings", () => {
    const badSource = `
      export interface MutationError {
        message?: string | null;
      }
      type MutationResult<T> = {
        result: T | null;
        errors: MutationError[];
      };
      interface MutationResult<T> {
        result: T | null;
      }
      export type MutationError = { code?: string };
    `;

    expect(findDuplicateSharedTypeDeclarations("lib/graphql/example.ts", badSource)).toEqual([
      { file: "lib/graphql/example.ts", line: 2, kind: "interface", name: "MutationError" },
      { file: "lib/graphql/example.ts", line: 5, kind: "type", name: "MutationResult" },
      { file: "lib/graphql/example.ts", line: 9, kind: "interface", name: "MutationResult" },
      { file: "lib/graphql/example.ts", line: 12, kind: "type", name: "MutationError" },
    ]);

    const goodSource = `
      import type { MutationError, MutationResult } from "@/lib/graphql/shared";
      export type { MutationError, MutationResult } from "./shared";
      // type MutationError = { message: string };
      /* export interface MutationResult<T> { result: T } */
      const sdl = "type MutationError { message: String }";
      export interface CustomMutationError extends MutationError {
        extra: string;
      }
      export type OrderResult = MutationResult<{ id: string }>;
    `;

    expect(findDuplicateSharedTypeDeclarations("lib/graphql/good.ts", goodSource)).toEqual([]);
  });
});

function runWebCheckScript(scriptRelPath: string): void {
  try {
    execFileSync(process.execPath, [resolve(WEB_ROOT, scriptRelPath)], {
      cwd: WEB_ROOT,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
  } catch (error) {
    const err = error as {
      status?: number | null;
      stdout?: string | Buffer;
      stderr?: string | Buffer;
      message?: string;
    };
    const stdout = String(err.stdout ?? "").trim();
    const stderr = String(err.stderr ?? "").trim();
    const details = [
      `${scriptRelPath} failed (exit ${err.status ?? "unknown"})`,
      stdout ? `stdout:\n${stdout}` : "",
      stderr ? `stderr:\n${stderr}` : "",
    ]
      .filter(Boolean)
      .join("\n\n");
    throw new Error(details || err.message || `${scriptRelPath} failed`);
  }
}

describe("i18n conventions (key parity and source CJK coverage)", () => {
  it("passes check-i18n-keys and check-i18n-coverage scripts", () => {
    runWebCheckScript("scripts/check-i18n-keys.mjs");
    runWebCheckScript("scripts/check-i18n-coverage.mjs");
  });
});
