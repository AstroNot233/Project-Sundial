// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import ts from "typescript";
import type { Offender } from "./ratchet-types.ts";

export const NODE_TEST_FILE = /^(?:tests\/)?scripts\/[^/]+\.test\.ts$/;
const TEST_FUNCTIONS = new Set(["test", "it", "default"]);
const TEST_MODIFIERS = new Set(["only", "skip", "todo"]);

function nodeTestImport(node: ts.Identifier, checker: ts.TypeChecker): ts.Declaration | undefined {
  const declaration = checker.getSymbolAtLocation(node)?.declarations?.[0];
  if (declaration === undefined) {
    return undefined;
  }
  const statement = ts.findAncestor(declaration, ts.isImportDeclaration);
  if (statement !== undefined && ts.isStringLiteral(statement.moduleSpecifier)
      && statement.moduleSpecifier.text === "node:test") {
    return declaration;
  }
  return undefined;
}

function member(expression: ts.Expression): { receiver: ts.Expression; name: string } | undefined {
  if (ts.isPropertyAccessExpression(expression)) {
    return { receiver: expression.expression, name: expression.name.text };
  }
  if (ts.isElementAccessExpression(expression) && ts.isStringLiteralLike(expression.argumentExpression)) {
    return { receiver: expression.expression, name: expression.argumentExpression.text };
  }
  return undefined;
}

function isNodeTest(expression: ts.Expression, checker: ts.TypeChecker): boolean {
  if (ts.isIdentifier(expression)) {
    const declaration = nodeTestImport(expression, checker);
    if (declaration === undefined) {
      return false;
    }
    if (ts.isImportClause(declaration)) {
      return declaration.phaseModifier !== ts.SyntaxKind.TypeKeyword;
    }
    return ts.isImportSpecifier(declaration) && !declaration.isTypeOnly
      && declaration.parent.parent.phaseModifier !== ts.SyntaxKind.TypeKeyword
      && TEST_FUNCTIONS.has((declaration.propertyName ?? declaration.name).text);
  }
  const access = member(expression);
  if (access === undefined || !ts.isIdentifier(access.receiver) || !TEST_FUNCTIONS.has(access.name)) {
    return false;
  }
  const declaration = nodeTestImport(access.receiver, checker);
  return declaration !== undefined && ts.isNamespaceImport(declaration)
    && declaration.parent.phaseModifier !== ts.SyntaxKind.TypeKeyword;
}

function isTestCall(node: ts.Node, checker: ts.TypeChecker): node is ts.CallExpression {
  if (!ts.isCallExpression(node)) {
    return false;
  }
  let callee: ts.Expression = node.expression;
  while (ts.isParenthesizedExpression(callee)) {
    callee = callee.expression;
  }
  if (isNodeTest(callee, checker)) {
    return true;
  }
  const access = member(callee);
  return access !== undefined && TEST_MODIFIERS.has(access.name)
    && isNodeTest(access.receiver, checker);
}

function testLocations(source: ts.SourceFile, checker: ts.TypeChecker): Offender[] {
  const locations: Offender[] = [];
  function visit(node: ts.Node): void {
    if (isTestCall(node, checker)) {
      const start = node.expression.getStart(source);
      const { line } = source.getLineAndCharacterOfPosition(start);
      locations.push({ path: source.fileName, line: line + 1 });
    }
    node.forEachChild(visit);
  }
  visit(source);
  return locations;
}

/// Resolve test names within the tracked scripts without loading dependencies.
export function nodeTestLocations(sources: ReadonlyMap<string, ts.SourceFile>): Offender[] {
  const options: ts.CompilerOptions = { noLib: true, noResolve: true, types: [] };
  const host: ts.CompilerHost = {
    ...ts.createCompilerHost(options),
    getCurrentDirectory: () => "/",
    getSourceFile: (file) => sources.get(file),
    readFile: (file) => sources.get(file)?.text,
    fileExists: (file) => sources.has(file),
  };
  const program = ts.createProgram([...sources.keys()], options, host);
  const checker = program.getTypeChecker();
  return [...sources.values()].flatMap((source) => testLocations(source, checker));
}
