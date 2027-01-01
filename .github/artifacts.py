"""Download only explicitly allowed files from an immutable, verified CI artifact."""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import zipfile

REPO = os.environ["GITHUB_REPOSITORY"]
SHA = os.environ["GITHUB_SHA"]


def api(path, binary=False):
    data = subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}"])
    return data if binary else json.loads(data)


def outputs(**values):
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
        for key, value in values.items():
            print(f"{key}={value}", file=file)


def stash_name():
    # Keep the vault cache independent of Smooth's version and Cargo.lock.
    key = hashlib.sha256()
    for cmd in [
        ["git", "ls-tree", "HEAD", "--", "winutil/third_party/stash", ".cargo",
         ".github/workflows/ci.yml", ".github/artifacts.py", ".github/stash.ps1", "rust-toolchain.toml"],
        ["rustc", "-vV"], ["cargo", "-V"],
    ]:
        key.update(subprocess.check_output(cmd))
    for name in ["RUSTFLAGS", "RUNNER_ARCH", "ImageOS", "ImageVersion"]:
        key.update(os.environ[name].encode() + b"\0")
    return "stash-" + key.hexdigest()


def trusted(run, commit):
    return (run["event"] == "push" and run["head_branch"] == "main"
            and run["path"] == ".github/workflows/ci.yml"
            and run["head_repository"]["full_name"] == REPO
            and run["repository"]["full_name"] == REPO
            and run["head_sha"] == commit and run["conclusion"] == "success"
            and run["status"] == "completed")


def extract(item, files):
    data = api(f"actions/artifacts/{item['id']}/zip", binary=True)
    if item.get("digest") != "sha256:" + hashlib.sha256(data).hexdigest():
        raise ValueError("Artifact SHA-256 mismatch")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if sorted(archive.namelist()) != sorted(files):
            raise ValueError("Unexpected artifact contents")
        dest = Path("verified")
        dest.mkdir()
        for filename in files:
            (dest / filename).write_bytes(archive.read(filename))


def current_stash():
    # The run-scoped endpoint also works for PR merge commits and tag fallback CI.
    run_id = int(os.environ["GITHUB_RUN_ID"])
    deadline = time.monotonic() + 1200
    next_check = time.monotonic() + 30
    while time.monotonic() < deadline:
        items = api(f"actions/runs/{run_id}/artifacts?per_page=100")["artifacts"]
        matches = [item for item in items if re.fullmatch(r"stash-[0-9a-f]{64}", item["name"])
                   and not item["expired"]]
        if matches:
            item, = matches
            if item["workflow_run"]["id"] != run_id:
                raise ValueError("Unexpected Stash run")
            extract(item, ["stash.exe"])
            digest = hashlib.sha256(Path("verified/stash.exe").read_bytes()).hexdigest()
            print(f"Verified {item['name']} from this run: {digest}")
            with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as file:
                print(f"SMOOTH_CI_STASH_SHA256={digest}", file=file)
            return
        if time.monotonic() >= next_check:
            jobs = api(f"actions/runs/{run_id}/jobs?filter=latest")["jobs"]
            for job in jobs:
                if job["name"].split(" / ")[-1] == "stash" and job["conclusion"] in ("failure", "cancelled", "timed_out"):
                    raise RuntimeError("Stash producer failed")
            next_check = time.monotonic() + 30
        time.sleep(8)
    raise TimeoutError("Stash was not uploaded within 20 minutes")


def restore(name, files, exact):
    items = api(f"actions/artifacts?name={name}&per_page=30")["artifacts"]
    for item in items:
        source = item.get("workflow_run")
        if not source or item["expired"] or item["name"] != name or source["head_branch"] != "main":
            continue
        if exact and source["head_sha"] != SHA:
            continue
        run = api(f"actions/runs/{source['id']}")
        if not trusted(run, SHA if exact else source["head_sha"]):
            continue
        extract(item, files)
        print(f"Verified {name} from {run['html_url']} at {run['head_sha']}")
        return True
    return False


if __name__ == "__main__":
    kind = sys.argv[1]
    if kind == "current":
        current_stash()
        sys.exit(0)
    filename = {"smooth": "smooth.exe", "stash": "stash.exe", "sessions": "session-tests.exe"}[kind]
    name = "smooth-x64" if kind == "smooth" else stash_name()
    if kind == "sessions":
        name = "sessions-" + name
    hit = restore(name, [filename], kind == "smooth") if os.getenv("ALLOW_REUSE") == "true" else False
    outputs(name=name, hit=str(hit).lower())
