// Decides the next version from what was merged since the last published release.
import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The first release is made by hand, so merging can't publish the project before anyone means to. */
export const FIRST = "0.1.0";
const levels = ["none", "patch", "minor", "major"];

export function level({ title, body = "", labels = [] }) {
  const overrides = levels.filter((l) => labels.includes("release:" + l));
  if (overrides.length > 1) throw Error("Conflicting release labels on " + title);
  if (overrides.length) return overrides[0];
  const match = /^([a-z]+)(?:\([^)]+\))?(!)?:\s/i.exec(title);
  if (match?.[2] || /^BREAKING[ -]CHANGE:/m.test(body)) return "major";
  switch (match?.[1].toLowerCase()) {
    case "feat":
      return "minor";
    case "docs":
    case "chore":
    case "test":
    case "ci":
    case "build":
      return "none";
    default:
      return "patch";
  }
}

export function nextVersion(tag, changes) {
  const parts = /^v(\d+)\.(\d+)\.(\d+)$/.exec(tag);
  if (!parts) throw Error("Expected a published vX.Y.Z release");
  const [major, minor, patch] = parts.slice(1).map(Number);
  const bump = changes.reduce((highest, change) => Math.max(highest, levels.indexOf(level(change))), 0);
  return ["", [major, minor, patch + 1].join("."), [major, minor + 1, 0].join("."), [major + 1, 0, 0].join(".")][bump];
}

export const firstVersion = (event) => (event === "workflow_dispatch" ? FIRST : "");

export function collectChanges(commits, pullsFor) {
  const changes = new Map();
  for (const commit of commits) {
    const pr = pullsFor(commit).find((p) => p.merged_at && p.base.ref === "main");
    if (pr) {
      changes.set(pr.number, { title: pr.title, body: pr.body ?? "", labels: pr.labels.map((l) => l.name) });
    } else {
      const [title, ...body] = commit.message.split("\n");
      changes.set(commit.sha, { title, body: body.join("\n") });
    }
  }
  return [...changes.values()];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const run = (bin, ...args) => execFileSync(bin, args, { encoding: "utf8", maxBuffer: 16 * 1024 * 1024 }).trim();
  const api = (route) => JSON.parse(run("gh", "api", "repos/" + process.env.GITHUB_REPOSITORY + "/" + route));
  const answer = (version, why) => {
    console.log(why, "Next:", version || "no release");
    appendFileSync(process.env.GITHUB_OUTPUT, "version=" + version + "\n");
  };
  // Drafts and prereleases don't count. Any other API failure still stops the run.
  if (!api("releases?per_page=100").some((r) => !r.draft && !r.prerelease)) {
    answer(firstVersion(process.env.GITHUB_EVENT_NAME), "Nothing is published yet. Run this workflow by hand to make the first release.");
  } else {
    const tag = api("releases/latest").tag_name;
    if (!/^v\d+\.\d+\.\d+$/.test(tag)) throw Error("Unexpected release tag");
    run("git", "merge-base", "--is-ancestor", tag, "HEAD");
    const history = run("git", "rev-list", "--first-parent", tag + "..HEAD");
    const commits = history ? history.split("\n").map((sha) => ({ sha, message: run("git", "show", "-s", "--format=%B", sha) })) : [];
    const changes = collectChanges(commits, (c) => api("commits/" + c.sha + "/pulls"));
    answer(nextVersion(tag, changes), `Published: ${tag} Changes: ${changes.length}`);
  }
}
