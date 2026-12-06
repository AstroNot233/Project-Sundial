// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-FileCopyrightText: 2026 Daniel Eremeev and the whowrote contributors
// SPDX-License-Identifier: GPL-3.0-only AND MIT

// Checks commit-message text in the local hook and commit trailers in CI.
//
// The log is read by people and agents whose first language differs, and a
// mixed-language history is harder to search than a uniform one. A name in a
// sign-off trailer is the documented exception, so trailers are exempt while
// the subject and body are not.
//
// A trailer block is the trailing run of `Key: value` lines after a blank line.
// The subject is never a trailer: `feat: add x` starts the message, so it stays
// in scope.
//
// `Co-authored-by` is reserved for people. An AI agent or reviewer belongs in
// an `Assisted-by` trailer, and an automation account is not a co-author.
//
// The identity data is a trimmed static copy of whowrote's registry at commit
// d9fcc50660062ee2d1eb7befc6ea7fe18a88561b. It keeps only explicit logins,
// exact emails and anchored name patterns; aliases, vendor-wide domains and
// free-text hints are omitted on purpose. Source:
// https://github.com/daniel63194/whowrote/tree/d9fcc50660062ee2d1eb7befc6ea7fe18a88561b/registry
// Copyright (c) 2026 Daniel Eremeev and the whowrote contributors, MIT.

import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const TRAILER_LINE = /^[A-Za-z][A-Za-z-]*: \S/u;
const SIGN_OFF = /^Signed-off-by: .+ <.+@.+>$/mu;
const COMMIT_FIELDS = 3;
const NON_ASCII = /[^ -~]/u;
const CO_AUTHOR_KEY = /^co-authored-by$/u;
const TRAILER_OUTPUT = /^([A-Za-z][A-Za-z0-9-]{0,63}):[ \t]*(.*)$/u;
const LOGIN_SHAPE = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(?:\[bot\])?$/u;
const GITHUB_NOREPLY =
  /^(?:\d{1,20}\+)?([A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(?:\[bot\])?)@users\.noreply\.github\.com$/iu;
const BOT_SUFFIX = /\[bot\]$/iu;
const BOT_WORD = /(?:^|[-_.\s])(?:ro)?bot$/iu;
const BOT_EMAIL_LOCAL = /^(?:bot|(?:[a-z0-9._%+-]{1,64}[-_.+])bot)$/iu;
const MAX_IDENTITY = 300;
// A full release range can exceed execFileSync's 1 MiB default; 64 MiB bounds
// memory while leaving room for the commit messages themselves.
const MAX_OUTPUT = 67_108_864;
const NODE_ARGUMENT_OFFSET = 2;
const NOT_FOUND = -1;

interface IdentityEntry {
  readonly label: string;
  readonly kind: "agent" | "bot";
  readonly logins?: readonly string[];
  readonly emails?: readonly string[];
  readonly names?: readonly string[];
}

interface CompiledIdentity extends IdentityEntry {
  readonly loginSet: ReadonlySet<string>;
  readonly emailSet: ReadonlySet<string>;
  readonly namePatterns: readonly RegExp[];
}

/// Unicode and dash normalization that keeps the whole value, so an email
/// after a long display name is still found before any per-field bound applies.
function normalizeStructural(value: string): string {
  return value
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .replace(/[\u2010-\u2015\u2212]/gu, "-");
}

/// Whitespace collapse and the length bound for one identity field. The bound
/// keeps regex checks cheap on untrusted input.
function normalizeIdentity(value: string): string {
  return normalizeStructural(value)
    .replace(/\s+/gu, " ")
    .trim()
    .slice(0, MAX_IDENTITY);
}

// Registry entries without an explicit login, email or name pattern are
// omitted rather than promoted from their generic aliases. The broad aliases
// whowrote also carries ("claude", "cursor", "jules", ...) are unsafe here
// because they can be people's names.
const IDENTITY_DATA: readonly IdentityEntry[] = [
  { label: "Aider", kind: "agent", emails: ["aider@aider.chat"] },
  { label: "Amp", kind: "agent", emails: ["amp@ampcode.com"] },
  { label: "Claude", kind: "agent", logins: ["claude[bot]"], emails: ["noreply@anthropic.com"], names: [String.raw`^Claude Code\b`, String.raw`^Claude (?:Opus|Sonnet|Haiku|Fable|Mythos)\b`] },
  { label: "Cline", kind: "agent", logins: ["cline-agent"] },
  { label: "Cursor", kind: "agent", emails: ["cursoragent@cursor.com"] },
  { label: "Devin", kind: "agent", logins: ["devin-ai-integration[bot]"], names: [String.raw`^Devin AI$`] },
  { label: "Factory Droid", kind: "agent", logins: ["factory-droid[bot]"] },
  { label: "Gemini CLI", kind: "agent", logins: ["gemini-cli[bot]"] },
  { label: "GitHub Copilot", kind: "agent", logins: ["Copilot", "copilot-swe-agent[bot]"], emails: ["copilot@github.com"], names: [String.raw`^(?:GitHub )?Copilot(?: App| Autofix powered by AI)?$`] },
  { label: "Jules", kind: "agent", logins: ["google-labs-jules[bot]"] },
  { label: "Mastra Code", kind: "agent", emails: ["noreply@mastra.ai"], names: [String.raw`^Mastra Code\b`] },
  { label: "Open SWE", kind: "agent", logins: ["open-swe[bot]"] },
  { label: "OpenAI Codex", kind: "agent", logins: ["chatgpt-codex-connector[bot]"], emails: ["noreply@openai.com", "codex@openai.com"] },
  { label: "OpenCode", kind: "agent", logins: ["opencode-agent[bot]"], emails: ["noreply@opencode.ai"] },
  { label: "OpenHands", kind: "agent", emails: ["openhands@all-hands.dev"] },
  { label: "Sentry Seer", kind: "agent", logins: ["seer-by-sentry[bot]"] },
  { label: "CodeRabbit", kind: "agent", logins: ["coderabbitai[bot]"], emails: ["noreply@coderabbit.ai"] },
  { label: "cubic", kind: "agent", logins: ["cubic-dev-ai[bot]"] },
  { label: "Cursor Bugbot", kind: "agent", logins: ["cursor[bot]"] },
  { label: "Ellipsis", kind: "agent", logins: ["ellipsis-dev[bot]"] },
  { label: "Gemini Code Assist", kind: "agent", logins: ["gemini-code-assist[bot]"] },
  { label: "GitHub Copilot code review", kind: "agent", logins: ["copilot-pull-request-reviewer[bot]"] },
  { label: "Greptile", kind: "agent", logins: ["greptile-apps[bot]"] },
  { label: "All Contributors", kind: "bot", logins: ["allcontributors[bot]"] },
  { label: "Dependabot", kind: "bot", logins: ["dependabot[bot]", "dependabot-preview[bot]"], emails: ["support@dependabot.com"] },
  { label: "GitHub", kind: "bot", logins: ["web-flow"], emails: ["noreply@github.com"] },
  { label: "GitHub Actions", kind: "bot", logins: ["github-actions[bot]", "github-actions"], emails: ["action@github.com", "actions@github.com", "github-actions@github.com"] },
  { label: "Graphite", kind: "bot", logins: ["graphite-app[bot]"] },
  { label: "Imgbot", kind: "bot", logins: ["imgbot[bot]", "imgbotapp"], emails: ["imgbothelp@gmail.com"] },
  { label: "Mergify", kind: "bot", logins: ["mergify[bot]"] },
  { label: "pre-commit.ci", kind: "bot", logins: ["pre-commit-ci[bot]"] },
  { label: "Release Please", kind: "bot", logins: ["release-please[bot]"] },
  { label: "Renovate", kind: "bot", logins: ["renovate[bot]", "renovate-bot"], emails: ["bot@renovateapp.com", "renovate@whitesourcesoftware.com"] },
  { label: "semantic-release", kind: "bot", logins: ["semantic-release-bot"], emails: ["semantic-release-bot@martynus.net"] },
  { label: "Snyk", kind: "bot", logins: ["snyk-bot"], emails: ["snyk-bot@snyk.io"] },
  { label: "Vercel", kind: "bot", logins: ["vercel[bot]"] },
];

const IDENTITIES: readonly CompiledIdentity[] = IDENTITY_DATA.map((entry) => ({
  ...entry,
  loginSet: new Set((entry.logins ?? []).map((login) => normalizeIdentity(login).toLowerCase())),
  emailSet: new Set((entry.emails ?? []).map((email) => normalizeIdentity(email).toLowerCase())),
  namePatterns: (entry.names ?? []).map((pattern) => new RegExp(pattern, "iu")),
}));

interface ParsedIdentity {
  readonly name?: string;
  readonly email?: string;
}

interface IdentityMatch {
  readonly kind: "agent" | "bot";
  readonly label: string;
}

interface Trailer {
  readonly key: string;
  readonly value: string;
  readonly line: string;
}

interface Offender {
  readonly trailer: Trailer;
  readonly match: IdentityMatch;
}

interface CommitRecord {
  readonly sha: string;
  readonly subject: string;
  readonly message: string;
}

function unquote(value: string): string {
  const trimmed = value.trim();
  const quoted =
    trimmed.length > 1 &&
    ((trimmed.startsWith("\"") && trimmed.endsWith("\"")) ||
      (trimmed.startsWith("'") && trimmed.endsWith("'")));
  return quoted ? trimmed.slice(1, trimmed.length - 1).trim() : trimmed;
}

/// Parses `Name <email>`, a bare email address, or a bare name. Only the last
/// angle-bracket pair is read, so display text before the address is harmless.
function parseIdentity(value: string): ParsedIdentity {
  const text = normalizeStructural(value);
  const left = text.lastIndexOf("<");
  const right = text.lastIndexOf(">");
  if (left !== NOT_FOUND && right > left) {
    const name = unquote(normalizeIdentity(text.slice(0, left)));
    const email = normalizeIdentity(text.slice(left + 1, right)).toLowerCase();
    return {
      ...(name === "" ? {} : { name }),
      ...(email === "" ? {} : { email }),
    };
  }
  const simple = normalizeIdentity(text);
  if (simple.includes("@") && !/\s/u.test(simple)) {
    return { email: simple.toLowerCase() };
  }
  return simple === "" ? {} : { name: unquote(simple) };
}

/// The login carried by a GitHub noreply address, with its numeric prefix
/// removed, plus a bare name that is itself a GitHub login shape.
function candidateLogins(identity: ParsedIdentity): string[] {
  const logins = new Set<string>();
  if (identity.email !== undefined) {
    const match = GITHUB_NOREPLY.exec(identity.email);
    if (match?.[1] !== undefined) logins.add(match[1].toLowerCase());
  }
  if (identity.name !== undefined && LOGIN_SHAPE.test(identity.name)) {
    logins.add(identity.name.toLowerCase());
  }
  return [...logins];
}

function matchesEntry(
  entry: CompiledIdentity,
  identity: ParsedIdentity,
  logins: readonly string[],
): boolean {
  if (logins.some((login) => entry.loginSet.has(login))) return true;
  if (identity.email !== undefined && entry.emailSet.has(identity.email)) return true;
  const name = identity.name;
  return name !== undefined && entry.namePatterns.some((pattern) => pattern.test(name));
}

/// A bot marker is an explicit `[bot]` suffix, a separated `bot` word, or a
/// bot-local-part email. `Talbot`, `Abbot` and `robot@example.com` do not
/// match the word and email forms.
function looksLikeBot(identity: ParsedIdentity, logins: readonly string[]): boolean {
  if (logins.some((login) => BOT_SUFFIX.test(login))) return true;
  if (identity.name !== undefined) {
    if (BOT_SUFFIX.test(identity.name) || BOT_WORD.test(identity.name)) return true;
  }
  if (logins.some((login) => BOT_WORD.test(login))) return true;
  if (identity.email !== undefined) {
    const at = identity.email.lastIndexOf("@");
    if (at > 0 && BOT_EMAIL_LOCAL.test(identity.email.slice(0, at))) return true;
  }
  return false;
}

function identify(identity: ParsedIdentity): IdentityMatch | undefined {
  const logins = candidateLogins(identity);
  for (const entry of IDENTITIES) {
    if (entry.kind === "agent" && matchesEntry(entry, identity, logins)) {
      return { kind: "agent", label: entry.label };
    }
  }
  for (const entry of IDENTITIES) {
    if (entry.kind === "bot" && matchesEntry(entry, identity, logins)) {
      return { kind: "bot", label: entry.label };
    }
  }
  return looksLikeBot(identity, logins)
    ? { kind: "bot", label: "unlisted bot" }
    : undefined;
}

function git(args: readonly string[], input?: string): string {
  return execFileSync("git", args, {
    encoding: "utf8",
    input,
    maxBuffer: MAX_OUTPUT,
  });
}

/// Normalizes only the parts Git trailer parsing depends on. The whole message
/// is not whitespace-collapsed, because line structure identifies the block.
function normalizeMessage(message: string): string {
  return message
    .replace(/^\uFEFF/u, "")
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .replace(/[\u2010-\u2015\u2212]/gu, "-")
    .replace(/\r\n?/gu, "\n")
    .replace(/^([\t ]*co-authored-by[\t ]*):[\t ]*/gimu, "Co-authored-by: ");
}

/// Uses Git's own trailer parser so a body sentence that merely mentions
/// `Co-authored-by:` is not mistaken for a trailer.
function parseTrailers(message: string): Trailer[] {
  const output = git(
    ["interpret-trailers", "--parse", "--no-divider"],
    normalizeMessage(message),
  );
  return output.split("\n").flatMap((line) => {
    const match = TRAILER_OUTPUT.exec(line);
    if (match?.[1] === undefined || match[2] === undefined) return [];
    return [{
      key: normalizeIdentity(match[1]).toLowerCase(),
      value: match[2],
      line,
    }];
  });
}

function coAuthorOffenders(message: string): Offender[] {
  return parseTrailers(message).flatMap((trailer) => {
    if (!CO_AUTHOR_KEY.test(trailer.key)) return [];
    const match = identify(parseIdentity(trailer.value));
    return match === undefined ? [] : [{ trailer, match }];
  });
}

function describeOffender(offender: Offender): string {
  if (offender.match.kind === "agent") {
    return `${offender.trailer.line} — AI agent (${offender.match.label}); ` +
      `use Assisted-by: ${offender.match.label} instead of Co-authored-by.`;
  }
  return `${offender.trailer.line} — automation account (${offender.match.label}); ` +
    "Co-authored-by is reserved for people, so remove this trailer.";
}

function stripComments(message: string): string {
  return message
    .split("\n")
    .filter((line) => !/^\s*#/u.test(line))
    .join("\n");
}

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

function englishOffenders(message: string): string[] {
  const lines = message.split("\n");
  return lines.slice(0, trailerBlockStart(lines))
    .filter((line) => NON_ASCII.test(line));
}

function checkMessageFile(messagePath: string): number {
  const message = readFileSync(messagePath, "utf8").replace(/\r\n?/gu, "\n");
  const nonEnglish = englishOffenders(message);
  let offenders: readonly Offender[];
  try {
    offenders = coAuthorOffenders(stripComments(message));
  } catch (error) {
    console.error(`Unable to parse commit trailers: ${error instanceof Error ? error.message : String(error)}`);
    return 1;
  }

  if (nonEnglish.length > 0) {
    console.error("Commit messages must be written in English (ASCII only).");
    console.error("Trailers such as Signed-off-by may hold a name.");
    for (const line of nonEnglish) {
      console.error(`  ${line}`);
    }
  }

  if (offenders.length > 0) {
    console.error("Co-authored-by is reserved for people.");
    for (const offender of offenders) {
      console.error(`  ${describeOffender(offender)}`);
    }
  }

  return nonEnglish.length === 0 && offenders.length === 0 ? 0 : 1;
}

function unsignedCommit(record: string): string | undefined {
  const [sha = "", first, second, ...extra] = record.split(" ");
  if (first !== undefined && second !== undefined && extra.length === 0 && isRoutineMerge(sha, first, second)) return undefined;
  const [shortSha, subject, message] = git(["show", "-s", "--no-show-signature",
    "--format=%h%x00%s%x00%B", sha, "--"]).split("\0", COMMIT_FIELDS);
  const trailers = git(["interpret-trailers", "--parse", "--no-divider"], message ?? "");
  return SIGN_OFF.test(trailers) ? undefined : `${shortSha ?? sha} ${subject ?? ""}`;
}

/// Routine only when `git merge-tree` reproduces the tree without conflicts; a hand-resolved conflict, including one kept to a parent's version, needs the trailer.
/// `git --attr-source` needs git 2.41+, below the ubuntu-24.04 runner's 2.56.1, so the replay reads the first parent's attributes, not the checkout's: a merge that also rewrites them is not routine.
function isRoutineMerge(sha: string, first: string, second: string): boolean {
  const result = spawnSync("git", ["--attr-source", first, "merge-tree", "--write-tree", "--no-messages", first, second], { encoding: "utf8" });
  return result.status === 0 && result.stdout === git(["rev-parse", `${sha}^{tree}`]);
}

function checkCommitRange(base: string, head: string): number {
  const commits = git(["rev-list", "--parents", "--reverse", `${base}..${head}`, "--"]).trim().split("\n").filter(Boolean);
  const unsigned = commits.map(unsignedCommit)
    .filter((commit) => commit !== undefined);

  if (unsigned.length === 0) {
    console.log("All commits in the range that need a sign-off satisfy the DCO check.");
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

/// Includes merge commits: their messages are part of the pushed range and can
/// carry a Co-authored-by trailer too.
function commitsInRange(base: string, head: string): CommitRecord[] {
  const records = git(["log", "--reverse", "--format=%h %H", `${base}..${head}`, "--"])
    .split("\n").filter((line) => line.trim() !== "");
  return records.map((record) => {
    const [sha, object] = record.trim().split(" ");
    if (sha === undefined || object === undefined) {
      throw new Error(`Unexpected git log record: ${record}`);
    }
    const commit = git(["cat-file", "commit", object]);
    const separator = commit.indexOf("\n\n");
    const message = separator === NOT_FOUND ? "" : commit.slice(separator + "\n\n".length);
    if (message.includes("\0")) {
      throw new Error(`Commit ${sha} contains a NUL byte in its message`);
    }
    return { sha, subject: message.split("\n", 1)[0]?.trim() ?? "", message };
  });
}

function checkCoAuthorRange(base: string, head: string): number {
  let commits: readonly CommitRecord[];
  try {
    commits = commitsInRange(base, head);
  } catch (error) {
    console.error(`Unable to read commits in ${base}..${head}: ${error instanceof Error ? error.message : String(error)}`);
    return 1;
  }

  const findings: { commit: CommitRecord; offender: Offender }[] = [];
  for (const commit of commits) {
    let offenders: readonly Offender[];
    try {
      offenders = coAuthorOffenders(commit.message);
    } catch (error) {
      console.error(`Unable to parse trailers for ${commit.sha}: ${error instanceof Error ? error.message : String(error)}`);
      return 1;
    }
    for (const offender of offenders) findings.push({ commit, offender });
  }

  if (findings.length === 0) {
    console.log(`All commits in ${base}..${head} reserve Co-authored-by for people.`);
    return 0;
  }

  console.error("Co-authored-by is reserved for people.");
  console.error("Use Assisted-by for AI agents and remove automation accounts from Co-authored-by.\n");
  let previousSha = "";
  for (const { commit, offender } of findings) {
    if (commit.sha !== previousSha) {
      const label = commit.subject === "" ? commit.sha : `${commit.sha} ${commit.subject}`;
      console.error(`  ${label}`);
      previousSha = commit.sha;
    }
    console.error(`    ${describeOffender(offender)}`);
  }
  return 1;
}

function main(argv: readonly string[]): number {
  const [argument, first, second] = argv;
  if (argument === "--range" && first !== undefined && second !== undefined) {
    return checkCommitRange(first, second);
  }
  if (argument === "--co-author-range" && first !== undefined && second !== undefined) {
    return checkCoAuthorRange(first, second);
  }
  if (argument === "--supports") {
    return first === "co-author-range" ? 0 : 1;
  }
  if (argument !== undefined && !argument.startsWith("--")) {
    return checkMessageFile(argument);
  }

  console.error(
    "usage: check-commit-message.ts <path-to-commit-message> | " +
    "--range <base> <head> | --co-author-range <base> <head>",
  );
  return 1;
}

function isDirectInvocation(path: string | undefined): boolean {
  if (path === undefined) return false;
  try {
    return pathToFileURL(resolve(path)).href === import.meta.url;
  } catch {
    return false;
  }
}

// `node <script>` puts the interpreter and the script path ahead of the
// arguments meant for this program. Importing this module in a test must not
// run the CLI.
if (isDirectInvocation(process.argv[1])) {
  process.exitCode = main(process.argv.slice(NODE_ARGUMENT_OFFSET));
}
