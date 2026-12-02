// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import ts from "typescript";
import type { RepositorySnapshot } from "./ratchet-snapshot.ts";
import type { MetricValue, Offender } from "./ratchet-types.ts";

const TEST_FILE = /^scripts\/[^/]+\.test\.ts$/;
const TS_FILE = /\.(?:[cm]?ts|tsx)$/;
const JS_FILE = /\.(?:[cm]?js|jsx)$/;
const ESLINT_DISABLE = /^\/[/*]\s*eslint-disable(?:-next-line|-line)?(?=\s|\*\/|$)/;
const ESLINT_RULE_OVERRIDE = /^\/\*\s*eslint\s+\S/;
// TypeScript also accepts a directive name followed immediately by other text.
const TS_LINE_DIRECTIVE = /^\/\/\/?\s*@ts-(expect-error|ignore)/;
const TS_BLOCK_DIRECTIVE = /^[/*]*\s*@ts-(expect-error|ignore)/;
const LAST_COMMENT_LINE = /[^\r\n\u2028\u2029]*$/;
const TEST_FUNCTIONS = new Set(["test", "it"]);
const TEST_MODIFIERS = new Set(["only", "skip", "todo"]);

type TypeScriptMetric =
  | "node_test_count"
  | "ts_any"
  | "ts_eslint_disable"
  | "ts_expect_error"
  | "ts_ignore";

type Locations = Map<TypeScriptMetric, Offender[]>;

const COUNTS = new WeakMap<RepositorySnapshot, Locations>();

function isTestCall(node: ts.Node): node is ts.CallExpression {
  if (!ts.isCallExpression(node)) {
    return false;
  }
  const callee = node.expression;
  if (ts.isIdentifier(callee)) {
    return TEST_FUNCTIONS.has(callee.text);
  }
  return ts.isPropertyAccessExpression(callee)
    && ts.isIdentifier(callee.expression)
    && TEST_FUNCTIONS.has(callee.expression.text)
    && TEST_MODIFIERS.has(callee.name.text);
}

function addLocation(
  locations: Locations,
  metric: TypeScriptMetric,
  source: ts.SourceFile,
  position: number,
): void {
  const { line } = source.getLineAndCharacterOfPosition(position);
  const offenders = locations.get(metric) ?? [];
  offenders.push({ path: source.fileName, line: line + 1 });
  locations.set(metric, offenders);
}

function scanSyntax(source: ts.SourceFile, locations: Locations): void {
  const testFile = TEST_FILE.test(source.fileName);
  const typedFile = TS_FILE.test(source.fileName);
  function visit(node: ts.Node): void {
    if (typedFile && node.kind === ts.SyntaxKind.AnyKeyword) {
      addLocation(locations, "ts_any", source, node.getStart(source));
    }
    if (testFile && isTestCall(node)) {
      addLocation(
        locations,
        "node_test_count",
        source,
        node.expression.getStart(source),
      );
    }
    node.forEachChild(visit);
  }
  visit(source);
}

function countDirective(
  source: ts.SourceFile,
  locations: Locations,
  range: ts.CommentRange,
): void {
  const comment = source.text.slice(range.pos, range.end);
  if (ESLINT_DISABLE.test(comment) || ESLINT_RULE_OVERRIDE.test(comment)) {
    addLocation(locations, "ts_eslint_disable", source, range.pos);
  }
  // TypeScript recognizes directives on the final line of a block comment.
  const lastLine = LAST_COMMENT_LINE.exec(comment)?.[0] ?? comment;
  const pattern = range.kind === ts.SyntaxKind.SingleLineCommentTrivia
    ? TS_LINE_DIRECTIVE
    : TS_BLOCK_DIRECTIVE;
  const directive = pattern.exec(lastLine);
  if (directive !== null) {
    const metric = directive[1] === "ignore" ? "ts_ignore" : "ts_expect_error";
    addLocation(locations, metric, source, range.end - lastLine.length);
  }
}

function scanComments(source: ts.SourceFile, locations: Locations): void {
  const seen = new Set<number>();
  function visit(node: ts.Node): void {
    // JSX text and template tokens can contain comment-like text of their own.
    if (node.kind === ts.SyntaxKind.JsxText || node.kind === ts.SyntaxKind.JSDoc) {
      return;
    }
    const children = node.getChildren(source);
    if (children.length > 0) {
      children.forEach(visit);
      return;
    }
    const start = node.getStart(source);
    const fullStart = node.getFullStart();
    if (fullStart >= start) {
      return;
    }
    const ranges = [
      ...(ts.getTrailingCommentRanges(source.text, fullStart) ?? []),
      ...(ts.getLeadingCommentRanges(source.text, fullStart) ?? []),
    ];
    for (const range of ranges) {
      if (range.end <= start && !seen.has(range.pos)) {
        seen.add(range.pos);
        countDirective(source, locations, range);
      }
    }
  }
  visit(source);
}

function scanTypeScript(snapshot: RepositorySnapshot): Locations {
  const locations: Locations = new Map();
  for (const file of snapshot.files) {
    if (!TS_FILE.test(file) && !JS_FILE.test(file)) {
      continue;
    }
    const source = ts.createSourceFile(
      file,
      snapshot.readText(file),
      ts.ScriptTarget.Latest,
    );
    scanSyntax(source, locations);
    scanComments(source, locations);
  }
  return locations;
}

export function typeScriptMetric(
  metric: TypeScriptMetric,
): (snapshot: RepositorySnapshot) => MetricValue {
  return (snapshot) => {
    const locations = COUNTS.get(snapshot) ?? scanTypeScript(snapshot);
    COUNTS.set(snapshot, locations);
    const offenders = locations.get(metric) ?? [];
    return { actual: offenders.length, offenders };
  };
}
