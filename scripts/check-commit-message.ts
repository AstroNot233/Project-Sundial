// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Checks commit-message text in the local hook and DCO sign-offs in CI.
//
// The log is read by people and agents whose first language differs, and a
// mixed-language history is harder to search than a uniform one. A name in a
// sign-off trailer is the documented exception, so trailers are exempt while
// the subject and body are not.
//
// A trailer block is the trailing run of `Key: value` lines after a blank line.
// The subject is never a trailer: `feat: add x` starts the message, so it stays
// in scope.

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const TRAILER_LINE = /^[A-Za-z][A-Za-z-]*: \S/;
// Match the sign-off value required by the local trailer hook in prek.toml.
const SIGN_OFF = /^Signed-off-by: .+ <.+@.+>$/m;
const COMMIT_FIELDS = 5;
// Anything outside printable ASCII is non-English text. Lines are checked
// individually, so the pattern never needs to reason about newlines.
const NON_ASCII = /[^ -~]/;

/// Index of the first line of the trailing trailer block, or the line count
/// when the message has none.
function trailerBlockStart(lines: readonly string[]): number {
  let index = lines.length - 1;

  while (index >= 0 && lines[index] === "") {
    index -= 1;
  }

  const lastTrailer = index;
  while (index >= 0 && TRAILER_LINE.test(lines[index] ?? "")) {
    index -= 1;
  }

  if (lastTrailer === index) {
    return lines.length;
  }

  // A trailer block follows a blank line; without one these are body lines.
  const separator = index >= 0 ? lines[index] : undefined;
  return separator === "" ? index + 1 : lines.length;
}

function checkMessageFile(messagePath: string): number {
  const lines = readFileSync(messagePath, "utf8").split("\n");
  const checkable = lines.slice(0, trailerBlockStart(lines));
  const offenders = checkable.filter((line) => NON_ASCII.test(line));

  if (offenders.length === 0) {
    return 0;
  }

  console.error("Commit messages must be written in English (ASCII only).");
  console.error("Trailers such as Signed-off-by may hold a name.");
  for (const line of offenders) {
    console.error(`  ${line}`);
  }
  return 1;
}

function git(args: readonly string[], input?: string): string {
  return execFileSync("git", args, { encoding: "utf8", input });
}

function unsignedCommit(sha: string, botEmail: string): string | undefined {
  const [shortSha, author, email, subject, message] = git([
    "show", "-s", "--no-show-signature", "--format=%h%x00%an%x00%ae%x00%s%x00%B",
    sha, "--",
  ]).split("\0", COMMIT_FIELDS);
  if (author?.endsWith("[bot]") || (botEmail !== "" && email === botEmail)) {
    return undefined;
  }

  const trailers = git(["interpret-trailers", "--parse", "--no-divider"], message ?? "");
  return SIGN_OFF.test(trailers) ? undefined : `${shortSha ?? sha} ${subject ?? ""}`;
}

function checkCommitRange(base: string, head: string, botEmail: string): number {
  const commits = git([
    "rev-list", "--no-merges", "--reverse", `${base}..${head}`, "--",
  ]).trim().split("\n").filter(Boolean);
  const unsigned = commits.map((sha) => unsignedCommit(sha, botEmail))
    .filter((commit) => commit !== undefined);

  if (unsigned.length === 0) {
    console.log("All non-merge human commits in the range satisfy the DCO sign-off check.");
    return 0;
  }

  for (const commit of unsigned) {
    console.error(`  ${commit} — missing a valid Signed-off-by: Name <email> trailer`);
  }
  console.error("\nOn your pull request branch:");
  console.error("  If only the tip commit needs a sign-off, run git commit --amend -s");
  console.error(`  For multiple commits or an earlier commit, run git rebase --signoff ${base}`);
  console.error("  Push the rewritten branch with git push --force-with-lease");
  return 1;
}

function main(argv: readonly string[]): number {
  const [argument, base, head] = argv;
  if (argument === "--range" && base !== undefined && head !== undefined) {
    return checkCommitRange(base, head, process.env.DCO_BOT_EMAIL ?? "");
  }
  if (argument !== undefined && argument !== "--range") {
    return checkMessageFile(argument);
  }

  console.error("usage: check-commit-message.ts <path-to-commit-message> | --range <base> <head>");
  return 1;
}

// `node <script>` puts the interpreter and the script path ahead of the
// arguments meant for this program.
const NODE_ARGUMENT_OFFSET = 2;

process.exitCode = main(process.argv.slice(NODE_ARGUMENT_OFFSET));
