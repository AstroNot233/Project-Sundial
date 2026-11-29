// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const CHECKER = fileURLToPath(new URL("./check-commit-message.ts", import.meta.url));

function git(cwd: string, ...args: string[]): string {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

function withRepository(run: (cwd: string) => void): void {
  const cwd = mkdtempSync(join(tmpdir(), "dco-check-"));
  try {
    git(cwd, "init", "--quiet", "--initial-branch=main", "--template=");
    git(cwd, "config", "core.hooksPath", ".git/hooks");
    git(cwd, "config", "commit.gpgsign", "false");
    git(cwd, "config", "user.name", "Contributor");
    git(cwd, "config", "user.email", "contributor@example.com");
    git(cwd, "commit", "--quiet", "--allow-empty", "-sm", "chore: start the repository");
    git(cwd, "switch", "--quiet", "-c", "change");
    run(cwd);
  } finally {
    rmSync(cwd, { recursive: true, force: true });
  }
}

function commit(cwd: string, subject: string, ...options: string[]): string {
  git(cwd, "commit", "--quiet", "--allow-empty", "-m", subject, ...options);
  return git(cwd, "rev-parse", "--short", "HEAD");
}

function check(
  cwd: string,
  args: readonly string[],
  botEmail = "",
): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, [CHECKER, ...args], {
    cwd,
    encoding: "utf8",
    env: { ...process.env, DCO_BOT_EMAIL: botEmail },
  });
}

const RANGE_ARGS = ["--range", "main", "HEAD"];

void test("accepts a valid sign-off without requiring other trailers", () => {
  withRepository((cwd) => {
    commit(cwd, "feat: add a change",
      "-m", "First part of the body.\n\n---\n\nSecond part of the body.",
      "-s", "--author", "Author <author@example.com>");
    const result = check(cwd, RANGE_ARGS);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("reports a missing sign-off and accepts the amended commit", () => {
  withRepository((cwd) => {
    writeFileSync(join(cwd, "change.txt"), "An example change.\n");
    git(cwd, "add", "change.txt");
    const sha = commit(cwd, "feat: add an unsigned change");
    const result = check(cwd, RANGE_ARGS);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(`${sha} feat: add an unsigned change`));
    assert.match(result.stderr, /missing a valid Signed-off-by/);
    assert.match(result.stderr, /git commit --amend -s/);
    assert.match(result.stderr, /git push --force-with-lease/);

    git(cwd, "commit", "--amend", "--no-edit", "-s");
    const amended = check(cwd, RANGE_ARGS);
    assert.equal(amended.status, 0, amended.stderr);
  });
});

void test("reports every missing or malformed sign-off before a signed tip", () => {
  withRepository((cwd) => {
    const missing = commit(cwd, "feat: add the first change");
    const malformed = commit(cwd, "fix: add a malformed sign-off",
      "-m", "Signed-off-by: Contributor <no-email>");
    const inBody = commit(cwd, "fix: add a sign-off to the body",
      "-m", "Signed-off-by: Contributor <contributor@example.com>\n\nMore body text.");
    const signed = commit(cwd, "test: add a signed tip", "-s");
    const result = check(cwd, RANGE_ARGS);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(`${missing} feat: add the first change`));
    assert.ok(result.stderr.includes(`${malformed} fix: add a malformed sign-off`));
    assert.ok(result.stderr.includes(`${inBody} fix: add a sign-off to the body`));
    assert.ok(!result.stderr.includes(signed));
    assert.match(result.stderr, /git rebase --signoff main/);
  });
});

void test("ignores an unsigned merge while checking commits on both sides", () => {
  withRepository((cwd) => {
    commit(cwd, "feat: add a signed change", "-s");
    git(cwd, "switch", "--quiet", "-c", "topic", "main");
    const topic = commit(cwd, "feat: add an unsigned change on the topic branch");
    git(cwd, "switch", "--quiet", "change");
    git(cwd, "merge", "--quiet", "--no-ff", "--no-edit", "topic");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");
    const result = check(cwd, RANGE_ARGS);
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(topic));
    assert.ok(!result.stderr.includes(merge));
  });
});

void test("exempts bot authors while still checking human commits in their pull request", () => {
  withRepository((cwd) => {
    commit(cwd, "build: update a dependency",
      "--author", "dependabot[bot] <automation@example.com>");
    const botEmail = "123+automation[bot]@users.noreply.github.com";
    commit(cwd, "build: update another dependency",
      "--author", `Dependency updater <${botEmail}>`);
    const botsOnly = check(cwd, RANGE_ARGS, botEmail);
    assert.equal(botsOnly.status, 0, botsOnly.stderr);

    const human = commit(cwd, "fix: adjust the update");
    const mixed = check(cwd, RANGE_ARGS, botEmail);
    assert.equal(mixed.status, 1);
    assert.ok(mixed.stderr.includes(human));
    assert.doesNotMatch(mixed.stderr, /update a dependency|update another dependency/);
  });
});

void test("keeps the commit-msg hook's English check and trailer exemption", () => {
  withRepository((cwd) => {
    const path = join(cwd, "COMMIT_EDITMSG");
    writeFileSync(path, "feat: add a change\n\nSigned-off-by: José <contributor@example.com>\n");
    const english = check(cwd, [path]);
    assert.equal(english.status, 0, english.stderr);

    writeFileSync(path, "feat: déjà vu\n");
    const nonAscii = check(cwd, [path]);
    assert.equal(nonAscii.status, 1);
    assert.match(nonAscii.stderr, /Commit messages must be written in English/);
  });
});
