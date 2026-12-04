// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

// Publishes the impact report on a pull request.
//
// The pull request workflow produces the analysis data. This script verifies
// the live head and renders the comment from validated data. A hidden marker
// lets later runs update the same bot comment.

import { execFileSync } from "node:child_process";
import { lstatSync, readFileSync } from "node:fs";

import { renderImpactArtifact } from "./impact-artifact.ts";
import { REPORT_MARKER } from "./impact-report.ts";

const MAX_COMMENT_LENGTH = 60_000;
const MAX_ARTIFACT_BYTES = 8_388_608;

function required(name: string): string {
  const value = process.env[name];
  if (value === undefined || value.length === 0) {
    throw new Error(`${name} is not set`);
  }
  return value;
}

/// Picks the existing marker comment, if any, so reruns update it.
function existingCommentId(
  gh: (args: readonly string[]) => string,
  repository: string,
  pullRequest: number,
): string | undefined {
  const output = gh([
    "api",
    `repos/${repository}/issues/${String(pullRequest)}/comments`,
    "--paginate",
    "--jq",
    `.[] | select(.user.login == "github-actions[bot]" and (.body | startswith(${JSON.stringify(REPORT_MARKER)}))) | .id`,
  ]);
  const id = output.split("\n").find((line) => line.trim().length > 0);
  return id?.trim();
}

function publish(
  target: { repository: string; pullRequest: number; headSha: string },
  body: string,
  token: string,
): void {
  if (body.length > MAX_COMMENT_LENGTH) {
    throw new Error(
      `impact comment is ${String(body.length)} characters; limit is ${String(MAX_COMMENT_LENGTH)}`,
    );
  }
  const environment = { ...process.env, GH_TOKEN: token };
  const ghWithToken = (args: readonly string[], body?: string): string =>
    execFileSync("gh", args, {
      encoding: "utf8",
      input: body,
      windowsHide: true,
      env: environment,
    });
  const { repository, pullRequest, headSha } = target;
  const commentId = existingCommentId(ghWithToken, repository, pullRequest);
  if (liveHead(repository, pullRequest, token) !== headSha) {
    console.log("The pull request is closed or its head has changed.");
    return;
  }
  if (commentId === undefined) {
    ghWithToken(
      [
        "api",
        "--method",
        "POST",
        `repos/${repository}/issues/${String(pullRequest)}/comments`,
        "--input",
        "-",
      ],
      JSON.stringify({ body }),
    );
    return;
  }
  ghWithToken(
    [
      "api",
      "--method",
      "PATCH",
      `repos/${repository}/issues/comments/${commentId}`,
      "--input",
      "-",
    ],
    JSON.stringify({ body }),
  );
}

function liveHead(repository: string, pullRequest: number, token: string): string {
  const output = execFileSync(
    "gh",
    [
      "api",
      `repos/${repository}/pulls/${String(pullRequest)}`,
      "--jq",
      'select(.state == "open") | .head.sha',
    ],
    {
      encoding: "utf8",
      windowsHide: true,
      env: { ...process.env, GH_TOKEN: token },
    },
  );
  return output.trim();
}

function readImpactData(path: string): unknown {
  const file = lstatSync(path);
  if (!file.isFile() || file.size > MAX_ARTIFACT_BYTES) {
    throw new Error("The impact artifact must be a regular JSON file within the size limit");
  }
  return JSON.parse(readFileSync(path, "utf8")) as unknown;
}

function main(): number {
  const repository = required("GITHUB_REPOSITORY");
  const pullRequest = Number(required("PR_NUMBER"));
  if (!Number.isSafeInteger(pullRequest) || pullRequest <= 0) {
    throw new Error("PR_NUMBER is not a pull request number");
  }
  const token = required("GH_TOKEN");
  const target = { repository, pullRequest, headSha: required("EXPECTED_HEAD_SHA") };
  const markdown = renderImpactArtifact(readImpactData(required("IMPACT_DATA")), target);
  const runUrl = `https://github.com/${repository}/actions/runs/${required("ANALYSIS_RUN_ID")}`;
  publish(
    target,
    `${markdown.trimEnd()}\n\nThe full report is attached to this run as the [\`pr-impact\` artifact](${runUrl}#artifacts).`,
    token,
  );
  return 0;
}

try {
  process.exit(main());
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(1);
}
