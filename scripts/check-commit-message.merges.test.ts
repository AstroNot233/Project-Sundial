// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

import { CHECKER, SIGN_OFF, commit, git, withRepository } from "./check-commit-message.fixtures.ts";

const RANGE = ["--range", "main", "HEAD"];
const CONFLICTED = "conflicted.txt";
const ATTRIBUTED = "conflicted.dat";
const ATTRIBUTES = ".gitattributes";
const LAST_LINE_ONLY = 1;

function check(cwd: string, args: readonly string[]): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, [CHECKER, ...args], { cwd, encoding: "utf8" });
}

/// Commits the staged change with a message that carries a sign-off trailer.
function signedCommit(cwd: string, subject: string): void {
  git(cwd, "commit", "--quiet", "-m", subject, "-m", SIGN_OFF);
}

/// Both branches change the same line, so the merge stops for a resolution.
/// A resolving commit stages `resolution` if given; otherwise the caller
/// finishes the merge itself.
function conflictingBranches(cwd: string, resolution?: string): void {
  git(cwd, "switch", "--quiet", "main");
  writeFileSync(join(cwd, CONFLICTED), "base\n");
  git(cwd, "add", CONFLICTED);
  signedCommit(cwd, "feat: add the conflicted file");
  git(cwd, "branch", "--force", "change", "main");
  git(cwd, "switch", "--quiet", "-c", "topic", "main");
  writeFileSync(join(cwd, CONFLICTED), "topic\n");
  git(cwd, "add", CONFLICTED);
  signedCommit(cwd, "feat: change the file on the topic branch");
  git(cwd, "switch", "--quiet", "change");
  writeFileSync(join(cwd, CONFLICTED), "change\n");
  git(cwd, "add", CONFLICTED);
  signedCommit(cwd, "feat: change the file on the change branch");
  // A user-level rerere cache would replay an earlier resolution and hide the
  // conflict this fixture needs.
  const merge = spawnSync("git", [
    "-c", "rerere.enabled=false",
    "-c", "rerere.autoupdate=false",
    "merge", "--no-ff", "--no-edit", "topic",
  ], {
    cwd,
    encoding: "utf8",
  });
  assert.notEqual(merge.status, 0, "the fixture needs a real merge conflict");
  writeFileSync(join(cwd, CONFLICTED), resolution ?? "resolved\n");
  git(cwd, "add", CONFLICTED);
}

/// One parent declares the file binary and the other treats it as text, so the
/// merge cannot resolve the two-sided edit. The resolution is the text-mode
/// three-way result, which also rewrites the attribute; the caller commits it.
function binaryConflictMerge(cwd: string): void {
  git(cwd, "switch", "--quiet", "main");
  writeFileSync(join(cwd, ATTRIBUTES), "*.dat binary\n");
  writeFileSync(join(cwd, ATTRIBUTED), "one\ntwo\nthree\n");
  git(cwd, "add", ATTRIBUTES, ATTRIBUTED);
  signedCommit(cwd, "feat: add a binary-attributed file");
  git(cwd, "branch", "--force", "change", "main");
  git(cwd, "switch", "--quiet", "-c", "topic", "main");
  writeFileSync(join(cwd, ATTRIBUTES), "*.dat text\n");
  writeFileSync(join(cwd, ATTRIBUTED), "one\ntwo\nTHREE\n");
  git(cwd, "add", ATTRIBUTES, ATTRIBUTED);
  signedCommit(cwd, "feat: treat the file as text on the topic branch");
  git(cwd, "switch", "--quiet", "change");
  writeFileSync(join(cwd, ATTRIBUTED), "ONE\ntwo\nthree\n");
  git(cwd, "add", ATTRIBUTED);
  signedCommit(cwd, "feat: change the file on the change branch");
  const merge = spawnSync("git", [
    "-c", "rerere.enabled=false",
    "-c", "rerere.autoupdate=false",
    "merge", "--no-ff", "--no-edit", "topic",
  ], {
    cwd,
    encoding: "utf8",
  });
  assert.notEqual(merge.status, 0, "the fixture needs a real merge conflict");
  writeFileSync(join(cwd, ATTRIBUTES), "*.dat text\n");
  writeFileSync(join(cwd, ATTRIBUTED), "ONE\ntwo\nTHREE\n");
  git(cwd, "add", ATTRIBUTES, ATTRIBUTED);
}

void test("passes a routine no-ff merge of a signed branch", () => {
  withRepository((cwd) => {
    git(cwd, "switch", "--quiet", "-c", "topic", "main");
    commit(cwd, "feat: add a signed topic commit", "-s");
    git(cwd, "switch", "--quiet", "change");
    commit(cwd, "feat: add a signed change commit", "-s");
    git(cwd, "merge", "--quiet", "--no-ff", "--no-edit", "topic");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("fails a merge that resolves a conflict without a sign-off", () => {
  withRepository((cwd) => {
    conflictingBranches(cwd, "resolved\n");
    git(cwd, "commit", "--quiet", "--no-edit");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(`${merge} Merge branch 'topic'`), result.stderr);
    assert.match(result.stderr, /missing a valid Signed-off-by/);
  });
});

void test("fails a conflict resolved by taking the topic branch's version", () => {
  withRepository((cwd) => {
    conflictingBranches(cwd, "topic\n");
    git(cwd, "commit", "--quiet", "--no-edit");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, "a parent-selected resolution still needs a trailer");
    assert.ok(result.stderr.includes(`${merge} Merge branch 'topic'`), result.stderr);
  });
});

void test("passes the same merge when the merge commit is signed", () => {
  withRepository((cwd) => {
    conflictingBranches(cwd, "resolved\n");
    git(cwd, "commit", "--quiet", "-s", "--no-edit");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("fails an unsigned merge that the first parent's attributes cannot replay", () => {
  withRepository((cwd) => {
    binaryConflictMerge(cwd);
    git(cwd, "commit", "--quiet", "--no-edit");
    // The merge commit's own attribute is text, so a replay that reads the
    // checkout resolves the file and would call this merge routine.
    const replay = spawnSync("git", ["merge-tree", "--write-tree", "--no-messages", "change", "topic"], {
      cwd,
      encoding: "utf8",
    });
    assert.equal(replay.status, 0, "the fixture needs a checkout-attribute replay to succeed");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(`${merge} Merge branch 'topic'`), result.stderr);
    assert.match(result.stderr, /missing a valid Signed-off-by/);
  });
});

void test("passes the same binary-resolution merge when the merge commit is signed", () => {
  withRepository((cwd) => {
    binaryConflictMerge(cwd);
    git(cwd, "commit", "--quiet", "-s", "--no-edit");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("passes a clean merge that changes a file both parents changed", () => {
  withRepository((cwd) => {
    const path = join(cwd, "both.txt");
    const lines = ["one", "two", "three", "four", "five"];
    git(cwd, "switch", "--quiet", "main");
    writeFileSync(path, `${lines.join("\n")}\n`);
    git(cwd, "add", "both.txt");
    signedCommit(cwd, "feat: add the shared file");
    git(cwd, "branch", "--force", "change", "main");
    git(cwd, "switch", "--quiet", "-c", "topic", "main");
    writeFileSync(path, ["ONE", ...lines.slice(1), ""].join("\n"));
    git(cwd, "add", "both.txt");
    signedCommit(cwd, "feat: change the first line on the topic branch");
    git(cwd, "switch", "--quiet", "change");
    const beforeLast = lines.slice(0, lines.length - LAST_LINE_ONLY);
    writeFileSync(path, [...beforeLast, "FIVE", ""].join("\n"));
    git(cwd, "add", "both.txt");
    signedCommit(cwd, "feat: change the last line on the change branch");
    git(cwd, "merge", "--quiet", "--no-ff", "--no-edit", "topic");
    // Both parents touched the file, so a combined diff lists it even though
    // the clean merge introduced no content of its own.
    const merge = git(cwd, "rev-parse", "HEAD");
    assert.notEqual(git(cwd, "diff-tree", "--cc", "--no-commit-id", "--name-only", "-r", merge), "");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("still fails an unsigned authored commit", () => {
  withRepository((cwd) => {
    const sha = commit(cwd, "feat: add an unsigned change");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(`${sha} feat: add an unsigned change`), result.stderr);
  });
});

void test("fails an unsigned octopus merge, which has no automatic equivalent", () => {
  withRepository((cwd) => {
    for (const name of ["one", "two"]) {
      git(cwd, "switch", "--quiet", "-c", name, "main");
      writeFileSync(join(cwd, `${name}.txt`), `${name}\n`);
      git(cwd, "add", `${name}.txt`);
      signedCommit(cwd, `feat: add the ${name} branch`);
    }
    git(cwd, "switch", "--quiet", "change");
    git(cwd, "merge", "--quiet", "--no-ff", "--no-edit", "one", "two");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");
    const result = check(cwd, RANGE);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(merge), result.stderr);
  });
});
