"""What the runs of the daily conformance say, through `gh`.

    conformance_runs.py green-tree SHA         exit 0 when a green run exists for the TREE of SHA
    conformance_runs.py issue RESULT REPORT    after a run on `main`: open, update or close the one issue

A release compares trees and not commits: a promotion makes a new commit with the same content.
Equal trees have equal workflow files, so a run of a changed workflow on a branch cannot stand for `main`.
"""
import json
import os
import subprocess
import sys

REPO = os.environ.get("GITHUB_REPOSITORY", "cordillera-labs/aitna")
WORKFLOW = "conformance-daily.yml"
TITLE = "The daily conformance run is red"


def api(path, *args):
    out = subprocess.run(["gh", "api", f"repos/{REPO}/{path}", *args], capture_output=True, text=True, check=False)
    if out.returncode:
        raise SystemExit(f"gh api {path}: {out.stderr.strip()}")
    return json.loads(out.stdout) if out.stdout.strip() else None


def green_runs(query=""):
    """The green runs, the newest first. A run of a pull request is not one: it tests a merge commit, and its
    `head_sha` names another tree."""
    runs = api(f"actions/workflows/{WORKFLOW}/runs?status=success&per_page=100{query}")["workflow_runs"]
    return [r for r in runs if r["event"] != "pull_request"]


def tree(sha):
    return api(f"git/commits/{sha}")["tree"]["sha"]


def green_tree(sha, runs=green_runs, tree=tree):
    want, seen = tree(sha), {}
    for run in runs():
        head = run["head_sha"]
        if head not in seen:
            seen[head] = tree(head)
        if seen[head] == want:
            print(f"Green daily conformance for this tree: {run['html_url']}")
            return 0
    print(f"No green daily conformance run has the tree of {sha}, so nothing is published.\n"
          f"Start one on this branch, and run the failed job again when it is green:\n"
          f"  gh workflow run {WORKFLOW} --ref {os.environ.get('GITHUB_REF_NAME', 'releases/latest')}", file=sys.stderr)
    return 1


def commits_since_green(head):
    runs = green_runs("&branch=main")
    if not runs:
        return "No run on `main` was green before."
    base = runs[0]["head_sha"]
    diff = api(f"compare/{base}...{head}")
    rows = [f"- {c['sha'][:9]} {c['commit']['message'].splitlines()[0]}" for c in diff["commits"]]
    return f"Commits since the last green run ({base[:9]}, {diff['total_commits']}):\n\n" + "\n".join(rows[-100:])


def issue(result, report):
    found = [i for i in api("issues?state=open&per_page=100") if i["title"] == TITLE and "pull_request" not in i]
    run = f"https://github.com/{REPO}/actions/runs/{os.environ['GITHUB_RUN_ID']}"
    if result == "success":
        for i in found:
            api(f"issues/{i['number']}/comments", "-f", f"body=Green again: {run}")
            api(f"issues/{i['number']}", "-X", "PATCH", "-f", "state=closed")
        return 0
    text = open(report).read() if os.path.exists(report) else "The run stopped before its report."
    body = f"{run}\n\n{commits_since_green(os.environ['GITHUB_SHA'])}\n\n{text[:50000]}"
    if found:
        api(f"issues/{found[0]['number']}", "-X", "PATCH", "-f", f"body={body}")
    else:
        api("issues", "-f", f"title={TITLE}", "-f", f"body={body}")
    return 0


if __name__ == "__main__":
    command, *args = sys.argv[1:]
    raise SystemExit({"green-tree": green_tree, "issue": issue}[command](*args))
