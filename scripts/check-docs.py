#!/usr/bin/env python3
from __future__ import annotations

import argparse
import pathlib
import re
import subprocess
import sys

LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE_RE = re.compile(r"```.*?```", re.DOTALL)
SECRET_NAME_RE = re.compile(
    r"(^|/)(\.env(\.[A-Za-z0-9_.-]+)?|id_rsa|id_ed25519|.*\.(pem|key))$"
)
URL_RE = re.compile(r"https?://")
RETIRED_TOKENS = ("strata-watch", "selfHeal", "runtimeAudit")
RULE_FILES = ("AGENTS.md", "RELIABILITY.md")


def check_diff_comments(root: pathlib.Path, errors: list[str], pr: list[str] | None) -> None:
    revisions = [[], ["--cached"]]
    if pr:
        revisions.append([f"{pr[0]}...{pr[1]}"])
    for revision in revisions:
        args = ["diff", "-U0", *revision, "--", "*.rs"]
        out = subprocess.check_output(
            ["git", "-C", str(root), *args], text=True, errors="replace"
        )
        cur_file = ""
        for line in out.splitlines():
            if line.startswith("+++ b/"):
                cur_file = line[6:]
                continue
            if not line.startswith("+") or line.startswith("+++"):
                continue
            text = line[1:].strip()
            if text.startswith("//") and not URL_RE.search(text):
                errors.append(
                    f"{cur_file}: added non-URL comment '{text[:72]}'"
                )


def tracked_files(root: pathlib.Path) -> list[str]:
    out = subprocess.check_output(
        ["git", "-C", str(root), "ls-files"], text=True
    )
    return [line for line in out.splitlines() if line]


def check_links(root: pathlib.Path, rel: str, errors: list[str]) -> None:
    path = root / rel
    if not path.is_file():
        return
    text = FENCE_RE.sub("", path.read_text(encoding="utf-8", errors="replace"))
    for raw in LINK_RE.findall(text):
        target = raw.split("#", 1)[0]
        if (
            not target
            or "://" in target
            or target.startswith(("mailto:", "data:"))
            or "<" in target
        ):
            continue
        resolved = (path.parent / target).resolve()
        if not resolved.exists():
            errors.append(f"{rel}: broken relative link '{raw}'")


def check_skill_duplication(root: pathlib.Path, errors: list[str]) -> None:
    agents = root / ".agents" / "skills"
    claude = root / ".claude" / "skills"
    if not (agents.is_dir() and claude.is_dir()):
        return
    agents_files = {
        str(p.relative_to(agents)): p.read_bytes()
        for p in sorted(agents.rglob("*"))
        if p.is_file()
    }
    claude_files = {
        str(p.relative_to(claude)): p.read_bytes()
        for p in sorted(claude.rglob("*"))
        if p.is_file()
    }
    if agents_files != claude_files:
        errors.append(".agents/skills and .claude/skills have diverged")


def check_root(root: pathlib.Path, pr: list[str] | None = None) -> list[str]:
    errors: list[str] = []
    files = tracked_files(root)

    for rel in files:
        if SECRET_NAME_RE.search(rel):
            errors.append(f"{rel}: tracked secret or env filename is forbidden")
        if rel.endswith(".md"):
            check_links(root, rel, errors)

    claude_md = root / "CLAUDE.md"
    if claude_md.is_file() and claude_md.stat().st_size > 200:
        errors.append(
            f"CLAUDE.md: {claude_md.stat().st_size} B exceeds 200 B pointer limit"
        )

    for name in RULE_FILES:
        p = root / name
        if not p.is_file():
            continue
        content = p.read_text(encoding="utf-8", errors="replace")
        for token in RETIRED_TOKENS:
            if token in content:
                errors.append(f"{name}: references retired token '{token}'")

    check_skill_duplication(root, errors)
    check_diff_comments(root, errors, pr)
    return errors


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("root", nargs="?", type=pathlib.Path, default=pathlib.Path("."))
    parser.add_argument("--pr", nargs=2, metavar=("BASE", "HEAD"))
    args = parser.parse_args(argv[1:])
    errors = check_root(args.root.resolve(), args.pr)
    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
