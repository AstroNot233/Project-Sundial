// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

import { CHECKER, SIGN_OFF, commit, commitMessage, git, withRepository } from "./check-commit-message.fixtures.ts";

const RANGE = ["--co-author-range", "main", "HEAD"];
// One character beyond the checker's 300-character identity field bound.
const OVERLONG_NAME_LENGTH = 301;
const LONG_NAME = "A".repeat(OVERLONG_NAME_LENGTH);

function check(cwd: string, args: readonly string[]): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, [CHECKER, ...args], { cwd, encoding: "utf8" });
}

void test("rejects an agent co-author while keeping human and Assisted-by trailers", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: attribute a mixed commit",
      "",
      "Co-authored-by: Jane <jane@example.com>",
      "Co-authored-by: Claude Code <noreply@anthropic.com>",
      "Assisted-by: Codex",
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /Claude/);
    assert.match(result.stderr, /Assisted-by: Claude/);
    assert.doesNotMatch(result.stderr, /Jane/);
    assert.doesNotMatch(result.stderr, /Assisted-by: Codex/);
  });
});

void test("rejects known names, logins, emails and model variants", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: disclose several agents",
      "",
      "Co-authored-by: Claude Opus 4.6 <noreply@anthropic.com>",
      "Co-authored-by: claude[bot] <209825114+claude[bot]@users.noreply.github.com>",
      "Co-authored-by: GitHub Copilot <copilot@example.com>",
      "Co-authored-by: Cursor Agent <cursoragent@cursor.com>",
      "Co-authored-by: aider (anthropic/claude-sonnet-4) <aider@aider.chat>",
      "Co-authored-by: Devin AI <devin@example.com>",
      "Co-authored-by: Mastra Code (anthropic/claude-fable-5) <noreply@mastra.ai>",
      "Co-authored-by: Copilot Autofix powered by AI <62310815+github-advanced-security[bot]@users.noreply.github.com>",
      "Co-authored-by: coderabbitai[bot] <coderabbit@example.com>",
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    for (const label of [
      "Claude",
      "GitHub Copilot",
      "Cursor",
      "Aider",
      "Devin",
      "Mastra Code",
      "CodeRabbit",
    ]) {
      assert.match(result.stderr, new RegExp(label));
    }
    assert.doesNotMatch(result.stderr, /automation account \(/);
  });
});

void test("normalizes case, whitespace, Unicode forms and CRLF", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: unicode trailers",
      "",
      "Co-authored-by：Claude Code ＜noreply@anthropic.com＞",
      "CO-AUTHORED-BY : Claude Opus 4.6 <noreply@anthropic.com>",
      "Co‑Authored‑By: Claude Sonnet 4.5 <noreply@anthropic.com>",
      "Co-authored-by:\tClaude Haiku 3.5 <noreply@anthropic.com>",
      "Co-\u200Bauthor\u200Bed-by: Claude Fable 5 <noreply@anthropic.com>",
      "Co-authored-by:\u00A0Claude Mythos 5 <noreply@anthropic.com>",
      SIGN_OFF,
      "",
    ].join("\r\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /Claude Code/);
    assert.match(result.stderr, /Claude Opus/);
    assert.match(result.stderr, /Claude Sonnet/);
    assert.match(result.stderr, /Claude Haiku/);
    assert.match(result.stderr, /Claude Fable/);
    assert.match(result.stderr, /Claude Mythos/);
  });
});

void test("ignores a Co-authored-by sentence in the body", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "docs: describe the attribution policy",
      "",
      "The old form looked like this:",
      "Co-authored-by: Claude <noreply@anthropic.com>",
      "",
      "Use Assisted-by instead.",
      "",
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("allows human near names, bot-like surnames and similar domains", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: credit people",
      "",
      "Co-authored-by: Claude Monet <claude@anthropic.example>",
      "Co-authored-by: Devin Griffin <devin@example.com>",
      "Co-authored-by: Jules Verne <jules@example.com>",
      "Co-authored-by: Talbot <talbot@example.com>",
      "Co-authored-by: Abbot <abbot@example.com>",
      "Co-authored-by: Jane <jane@anthropic.example>",
      "Co-authored-by: Jane <jane@openai.example>",
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 0, result.stderr);
  });
});

void test("rejects explicit bot accounts and bot markers", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: credit automation",
      "",
      "Co-authored-by: dependabot[bot] <dependabot@example.com>",
      "Co-authored-by: Release Bot <release@example.com>",
      "Co-authored-by: renovate-bot <renovate@example.com>",
      "Co-authored-by: release-bot@example.com",
      "Co-authored-by: web-flow <noreply@github.com>",
      "Co-authored-by: Jane <49699333+dependabot[bot]@users.noreply.github.com>",
      "Co-authored-by: Jane <123+novel[bot]@users.noreply.github.com>",
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /automation account \(Dependabot\)/);
    assert.match(result.stderr, /automation account \(unlisted bot\)/);
    assert.match(result.stderr, /remove this trailer/);
  });
});

void test("finds a known agent email after a long display name", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: long display name",
      "",
      `Co-authored-by: ${LONG_NAME} <noreply@anthropic.com>`,
      SIGN_OFF,
      "",
    ].join("\n"));

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /Claude/);
  });
});

void test("checks every commit in the range including a merge commit", () => {
  withRepository((cwd) => {
    git(cwd, "switch", "--quiet", "-c", "topic", "main");
    const agent = commitMessage(cwd, [
      "feat: agent commit",
      "",
      "Co-authored-by: Claude Code <noreply@anthropic.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    const bot = commitMessage(cwd, [
      "feat: bot commit",
      "",
      "Co-authored-by: dependabot[bot] <dependabot@example.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    git(cwd, "switch", "--quiet", "change");
    const human = commitMessage(cwd, [
      "feat: human commit",
      "",
      "Co-authored-by: Jane <jane@example.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    git(cwd, "merge", "--quiet", "--no-ff", "--no-edit", "-m", [
      "Merge topic",
      "",
      "Co-authored-by: Claude Opus 4.6 <noreply@anthropic.com>",
    ].join("\n"), "topic");
    const merge = git(cwd, "rev-parse", "--short", "HEAD");

    const result = check(cwd, RANGE);
    assert.equal(result.status, 1, result.stderr);
    assert.ok(result.stderr.includes(agent), result.stderr);
    assert.ok(result.stderr.includes(bot), result.stderr);
    assert.ok(result.stderr.includes(merge), result.stderr);
    assert.ok(!result.stderr.includes(human), result.stderr);
  });
});

void test("rejects a raw commit message containing a NUL byte", () => {
  withRepository((cwd) => {
    const base = git(cwd, "rev-parse", "main");
    const raw = execFileSync("git", ["cat-file", "commit", base], {
      cwd,
      encoding: "utf8",
    });
    const separator = raw.indexOf("\n\n");
    assert.ok(separator >= 0);
    const message = "feat: nul\n\nCo-authored-by: Claude Code <noreply@anthropic.com>\0\n";
    const path = join(cwd, "RAW_COMMIT");
    writeFileSync(path, `${raw.slice(0, separator)}\n\n${message}`);
    const sha = git(cwd, "hash-object", "-t", "commit", "-w", "--literally", path);
    const result = check(cwd, ["--co-author-range", "main", sha]);
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /NUL byte/);
  });
});

void test("keeps DCO and co-author checks independent", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: agent with a sign-off",
      "",
      "Co-authored-by: Claude Code <noreply@anthropic.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    assert.equal(check(cwd, ["--range", "main", "HEAD"]).status, 0);
    assert.equal(check(cwd, RANGE).status, 1);
  });

  withRepository((cwd) => {
    commit(cwd, "feat: human without a sign-off");
    assert.equal(check(cwd, ["--range", "main", "HEAD"]).status, 1);
    assert.equal(check(cwd, RANGE).status, 0);
  });
});

void test("commit-msg mode rejects an agent and accepts Assisted-by", () => {
  withRepository((cwd) => {
    const path = join(cwd, "COMMIT_EDITMSG");
    writeFileSync(path, [
      "feat: agent",
      "",
      "Co-authored-by: Claude Code <noreply@anthropic.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    const rejected = check(cwd, [path]);
    assert.equal(rejected.status, 1, rejected.stderr);
    assert.match(rejected.stderr, /Assisted-by: Claude/);

    writeFileSync(path, [
      "feat: long display name",
      "",
      `Co-authored-by: ${LONG_NAME} <noreply@anthropic.com>`,
      SIGN_OFF,
      "",
    ].join("\n"));
    const longName = check(cwd, [path]);
    assert.equal(longName.status, 1, longName.stderr);
    assert.match(longName.stderr, /Claude/);

    writeFileSync(path, [
      "feat: human",
      "",
      "Co-authored-by: Jane <jane@example.com>",
      "Assisted-by: Claude",
      SIGN_OFF,
      "",
    ].join("\n"));
    const accepted = check(cwd, [path]);
    assert.equal(accepted.status, 0, accepted.stderr);
  });
});

void test("runs the checker from a temporary copy outside the checkout path", () => {
  withRepository((cwd) => {
    commitMessage(cwd, [
      "feat: agent from a temp checker",
      "",
      "Co-authored-by: Claude Code <noreply@anthropic.com>",
      SIGN_OFF,
      "",
    ].join("\n"));
    const temporary = join(cwd, "check-commit-message.mts");
    writeFileSync(temporary, readFileSync(CHECKER));
    const result = spawnSync(process.execPath, [temporary, ...RANGE], {
      cwd,
      encoding: "utf8",
    });
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stderr, /Assisted-by: Claude/);
  });
});

void test("reports support for the co-author range mode", () => {
  assert.equal(check(process.cwd(), ["--supports", "co-author-range"]).status, 0);
  assert.equal(check(process.cwd(), ["--supports", "unknown"]).status, 1);
});
