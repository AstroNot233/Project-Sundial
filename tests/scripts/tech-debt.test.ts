// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import type { SpawnSyncReturns } from "node:child_process";
import { test } from "node:test";
import { computeMetrics } from "../../scripts/ratchet-metrics.ts";
import { RepositorySnapshot } from "../../scripts/ratchet-snapshot.ts";
import { approvalLogins } from "../../scripts/tech-debt-github.ts";
import { baseFiles, createRepository, removeRepository, writeFixture } from "../../scripts/ratchet-fixtures.ts";
import { adjacentWeek, isoWeek, LEDGER_PATH, parseLedger } from "../../scripts/tech-debt-ledger.ts";
import type { ClosedEntry, Exemption, Ledger, OpenEntry } from "../../scripts/tech-debt-ledger.ts";
import { audit, pullRequestChanges, validateRatchetCredit } from "../../scripts/tech-debt-policy.ts";
import type { PullRequest } from "../../scripts/tech-debt-policy.ts";

const FIRST_WEEK = "2026-W50";
const ENFORCED_WEEK = "2026-W51";
const CURRENT_WEEK = "2026-W52";
const MANIFEST = `schema_version = 1\nenforcement_start_week = "${FIRST_WEEK}"\n`;
const FILE = "apps/example/src/lib.rs";
const BASELINE = "tests/ci-ratchet.toml";
const PR_NUMBER = 101;
const OTHER_PR = 102;
const THIRD_PR = 103;
const QUOTA = 3;
const TWO_HOTFIXES = 2;
const PR: PullRequest = { number: PR_NUMBER, author: "contributor", labels: [], openedWeek: CURRENT_WEEK,
  currentWeek: CURRENT_WEEK, approvedBy: new Set(["maintainer"]), approvedByMaintainers: new Set(["maintainer"]) };

function ledger(parts: Partial<Ledger> = {}): Ledger {
  return { startWeek: FIRST_WEEK, entries: [], pauses: [], exemptions: [], ...parts };
}

function opened(id: string, metric = "prod_unwrap"): OpenEntry {
  return {
    id, kind: "unwrap", status: "open", metric, openedWeek: FIRST_WEEK,
    author: "contributor", issue: "AXO-52", severity: 1, effort: 1,
  };
}

function closed(entry: OpenEntry, details: Partial<ClosedEntry> = {}): ClosedEntry {
  return {
    ...entry, status: "closed", before: 1, after: 0, closedWeek: CURRENT_WEEK,
    verifiedBy: "maintainer", evidence: `${FILE}:1`, ...details,
  };
}

function hotfix(pr: number, week = CURRENT_WEEK): Exemption {
  return { pr, week, label: "hotfix", approvedBy: "maintainer", reason: "Incident mitigation",
    incident: "https://github.com/example/project/issues/1" };
}

void test("UTC reporting and enforcement cross the ISO week-year boundary", () => {
  assert.equal(isoWeek(new Date("2027-01-03T23:59:59Z")), "2026-W53");
  assert.equal(isoWeek(new Date("2027-01-04T00:00:00Z")), "2027-W01");
  assert.equal(adjacentWeek("2027-W01", "previous"), "2026-W53");
  assert.throws(() => parseLedger(MANIFEST.replace(FIRST_WEEK, "2027-W53")), /Invalid UTC ISO week/);
  assert.equal(audit(ledger(), FIRST_WEEK).enforced, false);
  assert.equal(audit(ledger(), ENFORCED_WEEK).enforced, true);
  assert.equal(audit(ledger(), ENFORCED_WEEK).missing, QUOTA);
  const paused = ledger({ pauses: [{ week: ENFORCED_WEEK, approvedWeek: FIRST_WEEK,
    approvedBy: "maintainer", reason: "Holiday" }] });
  assert.equal(audit(paused, ENFORCED_WEEK).enforced, false);
});

void test("late closures settle a shortfall once and cannot be backdated", () => {
  const entries = [opened("TD-1"), opened("TD-2"), opened("TD-3")];
  const closures = entries.map((entry) => closed(entry, { settlesWeek: ENFORCED_WEEK }));
  const base = ledger({ entries });
  const candidate = ledger({ entries: closures });
  assert.equal(pullRequestChanges(base, candidate, PR).result.missing, 0);
  assert.equal(audit(candidate, CURRENT_WEEK).missing, QUOTA);
  assert.throws(() => pullRequestChanges(ledger(), candidate, PR), /registered open/);
  assert.throws(() => pullRequestChanges(base, ledger(), PR), /remove registered/);
  const backdated = entries.map((entry) => closed(entry, { closedWeek: ENFORCED_WEEK }));
  assert.throws(() => pullRequestChanges(base, ledger({ entries: backdated }), PR), /close during the pull request/);
  const selfVerified = entries.map((entry) => closed(entry, { verifiedBy: PR.author }));
  assert.throws(() => pullRequestChanges(base, ledger({ entries: selfVerified }), PR), /named independent verifier/);
  assert.throws(() => pullRequestChanges(base, candidate, { ...PR, approvedBy: new Set() }), /named independent verifier/);
});

void test("registrations and closures recorded during an open pull request survive a week change", () => {
  const earlier = { ...PR, openedWeek: ENFORCED_WEEK };
  const item = opened("TD-1");
  const recorded = closed(item, { closedWeek: ENFORCED_WEEK });
  const base = ledger({ entries: [item] });
  assert.throws(() => pullRequestChanges(base, ledger({ entries: [recorded] }), earlier), /requires settles_week/);
  const settlement = { ...recorded, settlesWeek: ENFORCED_WEEK };
  const result = pullRequestChanges(base, ledger({ entries: [settlement] }), earlier);
  assert.deepEqual(result.result.closures, [settlement]);
  const registration = { ...opened("TD-2"), openedWeek: ENFORCED_WEEK };
  assert.deepEqual(pullRequestChanges(ledger(), ledger({ entries: [registration] }), earlier).closures, []);
});

void test("hotfix records carry capped quota and an expired label gives no exemption", () => {
  const base = ledger({ exemptions: [hotfix(OTHER_PR)] });
  const candidate = ledger({ exemptions: [hotfix(OTHER_PR), hotfix(PR_NUMBER)] });
  const labelled = { ...PR, labels: ["hotfix"] };
  assert.equal(pullRequestChanges(base, candidate, labelled).exemption?.pr, PR_NUMBER);
  assert.throws(() => pullRequestChanges(base, candidate, PR), /matching GitHub label/);
  assert.equal(pullRequestChanges(candidate, candidate, labelled).exemption?.pr, PR_NUMBER);
  assert.throws(() => pullRequestChanges(base, candidate, { ...labelled, approvedByMaintainers: new Set() }), /named maintainer/);
  assert.equal(audit(candidate, adjacentWeek(CURRENT_WEEK, "next")).carryOver, TWO_HOTFIXES);
  const third = ledger({ exemptions: [...candidate.exemptions, hotfix(THIRD_PR)] });
  assert.throws(() => pullRequestChanges(candidate, third, { ...labelled, number: THIRD_PR }), /At most 2/);
  const grace = { pr: PR_NUMBER, week: ENFORCED_WEEK, label: "debt-exempt",
    approvedBy: "maintainer", reason: "Emergency" } as const;
  const expired = ledger({ exemptions: [grace] });
  const acrossWeeks = { ...labelled, openedWeek: ENFORCED_WEEK };
  const withoutReview = { ...acrossWeeks, approvedByMaintainers: new Set<string>() };
  assert.equal(pullRequestChanges(ledger(), expired, withoutReview).exemption, undefined);
  assert.equal(pullRequestChanges(expired, ledger({ exemptions: [grace, hotfix(PR_NUMBER)] }), acrossWeeks).exemption?.week, CURRENT_WEEK);
});

function baseline(changes: Readonly<Record<string, number>>): string {
  let text = baseFiles()[BASELINE] ?? "";
  for (const [metric, number] of Object.entries(changes)) {
    text = text.replace(`${metric} = 0`, `${metric} = ${String(number)}`);
  }
  return text;
}

void test("credit spends both the claimed metric and its aggregate and rejects other regressions", () => {
  const root = createRepository(baseFiles());
  const after = new Map(computeMetrics(new RepositorySnapshot(root)));
  removeRepository(root);
  const before = new Map(after).set("prod_unwrap", { actual: 1, offenders: [] })
    .set("panic_family_total", { actual: 1, offenders: [] });
  const item = closed(opened("TD-1"));
  assert.doesNotThrow(() => { validateRatchetCredit([item], before, after); });
  assert.throws(() => { validateRatchetCredit([item, { ...item, id: "TD-2", metric: "panic_family_total" }], before, after); }, /insufficient net improvement/);
  const moved = new Map(after).set("panic_family_total", { actual: 1, offenders: [] });
  assert.throws(() => { validateRatchetCredit([item], before, moved); }, /panic_family_total/);
  const regressed = new Map(after).set("prod_unreachable", { actual: 1, offenders: [] });
  assert.throws(() => { validateRatchetCredit([item], before, regressed); }, /prod_unreachable regressed/);
  assert.throws(() => { validateRatchetCredit([{ ...item, before: QUOTA }], before, after); }, /match the base/);
  for (const metric of ["files_at_or_above_480", "duplicate_extra_versions"]) {
    const subsetBefore = new Map(after).set(metric, { actual: 1, offenders: [] });
    assert.doesNotThrow(() => { validateRatchetCredit([closed(opened("TD-1", metric))], subsetBefore, after); });
  }
  const duplicates = new Map(after).set("duplicate_crate_names", { actual: 1, offenders: [] })
    .set("duplicate_extra_versions", { actual: 1, offenders: [] });
  const claims = [closed(opened("TD-1", "duplicate_crate_names")), closed(opened("TD-2", "duplicate_extra_versions"))];
  assert.throws(() => { validateRatchetCredit(claims, duplicates, after); }, /insufficient net improvement/);
});

void test("only current-head approvals from human accounts qualify", () => {
  const head = "current";
  const user = (login: string): object => ({ login, type: "User" });
  const reviews = [
    { user: user("Maintainer"), state: "APPROVED", commit_id: head },
    { user: user("Maintainer"), state: "COMMENTED", commit_id: head },
    { user: user("old"), state: "APPROVED", commit_id: "previous" },
    { user: user("dismissed"), state: "DISMISSED", commit_id: head, submitted_at: "2026-12-02T02:00:00Z" },
    { user: user("dismissed"), state: "APPROVED", commit_id: head, submitted_at: "2026-12-02T01:00:00Z" },
    { user: user("changes"), state: "CHANGES_REQUESTED", commit_id: head, submitted_at: "2026-12-02T02:00:00Z" },
    { user: user("changes"), state: "APPROVED", commit_id: head, submitted_at: "2026-12-02T01:00:00Z" },
    { user: { login: "bot", type: "Bot" }, state: "APPROVED", commit_id: head },
  ];
  assert.deepEqual([...approvalLogins(reviews, head)], ["maintainer"]);
});

void test("ledger validation rejects same-week and self-verified closures", () => {
  const entry = `[[entry]]
id = "TD-1"
status = "closed"
kind = "unwrap"
metric = "prod_unwrap"
opened_week = "${FIRST_WEEK}"
closed_week = "${ENFORCED_WEEK}"
before = 1
after = 0
author = "contributor"
verified_by = "maintainer"
evidence = "${FILE}:1"
issue = "AXO-52"
severity = 1
effort = 1
`;
  assert.equal(parseLedger(MANIFEST + entry).entries.length, 1);
  assert.throws(() => parseLedger(MANIFEST + entry.replace(ENFORCED_WEEK, FIRST_WEEK)), /later closing week/);
  assert.throws(() => parseLedger(MANIFEST + entry.replace("maintainer", "CONTRIBUTOR")), /separate reviewer/);
  assert.throws(() => parseLedger(MANIFEST + entry + entry), /Duplicate ledger record/);
});

function fixtureRun(root: string, command: string, env?: NodeJS.ProcessEnv): SpawnSyncReturns<string> {
  return spawnSync(process.execPath, ["--input-type=module", "--eval", `
    import { checkPullRequest, run } from ${JSON.stringify(new URL("../../scripts/tech-debt.ts", import.meta.url).href)};
    if (${JSON.stringify(command)} === "check-pr") {
      process.exitCode = checkPullRequest(process.cwd(), process.env.DEBT_BASE_SHA, process.env.DEBT_CANDIDATE, {
        ...${JSON.stringify(PR)}, approvedBy: new Set(["maintainer"]), approvedByMaintainers: new Set(["maintainer"]),
      }) ? 0 : 1;
    } else {
      process.exitCode = run(${JSON.stringify(command)}, process.cwd(), new Date("2026-12-21T06:00:00Z"));
    }
  `], { cwd: root, env, encoding: "utf8" });
}

void test("weekly audit enforces the quota after the reporting week", () => {
  const root = createRepository({ ...baseFiles(), [LEDGER_PATH]: MANIFEST });
  try {
    const result = fixtureRun(root, "audit-week");
    assert.equal(result.status, 1, result.stderr);
    assert.match(result.stdout, /2026-W51/);
    assert.match(result.stdout, /Missing: 3/);
    writeFixture(root, LEDGER_PATH, MANIFEST.replace(FIRST_WEEK, CURRENT_WEEK));
    const grace = fixtureRun(root, "audit-week");
    assert.equal(grace.status, 0, grace.stderr);
    assert.match(grace.stdout, /Reporting only/);
  } finally {
    removeRepository(root);
  }
});

function commitFixtures(root: string): void {
  execFileSync("git", ["add", "--all"], { cwd: root });
  execFileSync("git", ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.com",
    "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "test: close debt"], { cwd: root });
}

function registration(index: number, status: "open" | "closed"): string {
  return `[[entry]]
id = "TD-${String(index)}"
status = "${status}"
kind = "unwrap"
metric = "prod_unwrap"
opened_week = "${FIRST_WEEK}"
author = "contributor"
issue = "AXO-52"
severity = 1
effort = 1
`;
}

function closingRecord(index: number, evidence: string): string {
  return `${registration(index, "closed")}closed_week = "${CURRENT_WEEK}"
settles_week = "${ENFORCED_WEEK}"
before = ${String(QUOTA)}
after = 0
verified_by = "maintainer"
evidence = "${evidence}"
`;
}

void test("PR check passes a verified catch-up and rejects evidence outside the changed lines", () => {
  const entries = Array.from({ length: QUOTA }, (_, index) => index + 1);
  const registrations = MANIFEST + entries.map((index) => registration(index, "open")).join("\n");
  const rust = "fn example() {\n  a.unwrap();\n  b.unwrap();\n  c.unwrap();\n  unrelated();\n}\n";
  const root = createRepository({
    ...baseFiles(),
    [LEDGER_PATH]: registrations,
    [BASELINE]: baseline({ prod_unwrap: QUOTA, panic_family_total: QUOTA }),
    [FILE]: rust,
  });
  try {
    const base = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
    const env = { ...process.env, DEBT_BASE_SHA: base, DEBT_CANDIDATE: "HEAD" };
    writeFixture(root, FILE, "fn example() {\n}\n");
    writeFixture(root, BASELINE, baseline({}));
    writeFixture(root, LEDGER_PATH, MANIFEST + entries.map((index) => closingRecord(index, `base:${FILE}:${String(index + 1)}`)).join("\n"));
    commitFixtures(root);
    const result = fixtureRun(root, "check-pr", env);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Missing: 0/);
    const accepted = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
    writeFixture(root, FILE, "");
    commitFixtures(root);
    const historical = fixtureRun(root, "check-pr", { ...env, DEBT_BASE_SHA: accepted });
    assert.equal(historical.status, 0, historical.stderr);
    assert.match(historical.stdout, /Missing: 0/);
    writeFixture(root, FILE, "fn example() {\n}\n");
    const unrelatedLine = rust.split("\n").findIndex((line) => line.includes("unrelated")) + 1;
    writeFixture(root, LEDGER_PATH, MANIFEST + entries.map((index) => closingRecord(index,
      index === 1 ? `base:${FILE}:${String(unrelatedLine)}` : `base:${FILE}:${String(index + 1)}`)).join("\n"));
    commitFixtures(root);
    const invalid = fixtureRun(root, "check-pr", env);
    assert.equal(invalid.status, 1);
    assert.match(invalid.stderr, /changed line linked to prod_unwrap/);
    writeFixture(root, LEDGER_PATH, registrations);
    commitFixtures(root);
    const missing = fixtureRun(root, "check-pr", env);
    assert.equal(missing.status, 1);
    assert.match(missing.stdout, /Missing: 3/);
  } finally {
    removeRepository(root);
  }
});
