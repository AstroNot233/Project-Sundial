import { setTimeout } from "node:timers/promises";

const API = "https://api.github.com";
const SHA = /^[a-f0-9]{40}$/;
const HTTP_NOT_FOUND = 404;
const HTTP_RETRY = 500;
const REQUEST_TRIES = 3;
const RETRY_MS = 2000;
const REQUEST_TIMEOUT_MS = 15000;
const STATUS_CONTEXT = "Weekly debt quota";
const GITHUB_ACTIONS_APP_ID = 15368;

export type JsonObject = Record<string, unknown>;
export type Status = "success" | "failure" | "pending" | "error";

export function object(value: unknown): JsonObject {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("Expected a GitHub API object");
  }
  return Object.fromEntries(Object.entries(value));
}

export function text(value: unknown): string {
  if (typeof value !== "string") {
    throw new Error("Expected text in GitHub API data");
  }
  return value;
}

export function sha(value: unknown): string {
  const commit = text(value);
  if (!SHA.test(commit)) {
    throw new Error("Invalid GitHub commit SHA");
  }
  return commit;
}

export function prNumber(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 1) {
    throw new Error("Invalid GitHub pull request number");
  }
  return value;
}

export class GitHub {
  private readonly repo: string;
  private readonly headers: Readonly<Record<string, string>>;

  constructor(repo: string, token: string) {
    if (!/^[\w.-]+\/[\w.-]+$/.test(repo) || !token) {
      throw new Error("GITHUB_REPOSITORY and GH_TOKEN are required");
    }
    this.repo = repo;
    this.headers = { authorization: `Bearer ${token}`, accept: "application/vnd.github+json", "content-type": "application/json" };
  }

  private async request(path: string, body?: JsonObject): Promise<Response> {
    for (let attempt = 1; ; attempt += 1) {
      try {
        const options: RequestInit = body === undefined ? {} : {
          method: "POST", body: JSON.stringify(body),
        };
        const response = await fetch(`${API}/repos/${this.repo}${path}`, {
          ...options, headers: this.headers, signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        if (body !== undefined || response.status < HTTP_RETRY || attempt === REQUEST_TRIES) {
          return response;
        }
        await response.body?.cancel();
      } catch (error) {
        if (body !== undefined || attempt === REQUEST_TRIES) {
          throw error;
        }
      }
      await setTimeout(RETRY_MS);
    }
  }

  async read(path: string): Promise<unknown> {
    const response = await this.request(path);
    if (!response.ok) {
      throw new Error(`GitHub returned ${String(response.status)} for ${path}`);
    }
    return response.json();
  }

  async list(path: string): Promise<JsonObject[]> {
    const results: JsonObject[] = [];
    const separator = path.includes("?") ? "&" : "?";
    for (let page = 1; ; page += 1) {
      const response = await this.request(`${path}${separator}per_page=100&page=${String(page)}`);
      if (!response.ok) {
        throw new Error(`GitHub returned ${String(response.status)} for ${path}`);
      }
      const data: unknown = await response.json();
      if (!Array.isArray(data)) {
        throw new Error(`Expected a GitHub list for ${path}`);
      }
      results.push(...data.map(object));
      if (!response.headers.get("link")?.includes('rel="next"')) {
        return results;
      }
    }
  }

  async maintainer(login: string): Promise<boolean> {
    const response = await this.request(`/collaborators/${encodeURIComponent(login)}/permission`);
    if (response.status === HTTP_NOT_FOUND) {
      return false;
    }
    if (!response.ok) {
      throw new Error(`GitHub could not verify maintainer permission for ${login}`);
    }
    const data = object(await response.json());
    return data.role_name === "admin" || data.role_name === "maintain";
  }

  async quotaRequired(): Promise<boolean> {
    const rules = await this.list("/rules/branches/main");
    return rules.some((rule) => {
      if (rule.type !== "required_status_checks") {
        return false;
      }
      const checks = object(rule.parameters).required_status_checks;
      return Array.isArray(checks) && checks.map(object).some((check) =>
        check.context === STATUS_CONTEXT && check.integration_id === GITHUB_ACTIONS_APP_ID);
    });
  }

  async mainHead(): Promise<string> {
    const main = object(await this.read("/git/ref/heads/main"));
    return sha(object(main.object).sha);
  }

  async publish(
    number: number, head: string, state: Status, details: string,
    verify: () => Promise<void>, clearOnly = false,
  ): Promise<void> {
    const targetUrl = `https://github.com/${this.repo}/pull/${String(number)}`;
    const prior = await this.currentStatus(head);
    if (clearOnly && !await this.ownsBlockingStatus(prior, targetUrl, head, number)) {
      return;
    }
    await verify();
    if (prior?.state === state && prior.description === details && prior.target_url === targetUrl) {
      return;
    }
    const response = await this.request(`/statuses/${head}`, {
      context: STATUS_CONTEXT, state, description: details, target_url: targetUrl,
    });
    if (!response.ok) {
      throw new Error(`GitHub refused the debt status with HTTP ${String(response.status)}`);
    }
  }

  private async currentStatus(head: string): Promise<JsonObject | undefined> {
    const { statuses } = object(await this.read(`/commits/${head}/status`));
    if (!Array.isArray(statuses)) {
      throw new Error("GitHub did not return commit statuses");
    }
    return statuses.map(object).find(({ context }) => context === STATUS_CONTEXT);
  }

  private async ownsBlockingStatus(
    prior: JsonObject | undefined, targetUrl: string, head: string, number: number,
  ): Promise<boolean> {
    if (!prior || (prior.state !== "failure" && prior.state !== "pending" && prior.state !== "error")) {
      return false;
    }
    if (prior.target_url === targetUrl) {
      return true;
    }
    if (prior.target_url !== null || prior.state !== "failure"
        || (prior.description !== "Pull request conflicts with main" && prior.description !== "Weekly debt quota shortfall")) {
      return false;
    }
    const pulls = await this.list(`/commits/${head}/pulls`);
    return pulls.length === 1 && pulls.some((pr) => prNumber(pr.number) === number);
  }
}
