#!/usr/bin/env python3
from __future__ import annotations

import argparse
import os
import pathlib
import re
import subprocess
import sys

LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE_RE = re.compile(r"```.*?```", re.DOTALL)
SECRET_NAME_RE = re.compile(
    r"(^|/)(\.env(\.[A-Za-z0-9_.-]+)?|id_rsa|id_ed25519|.*\.(pem|key))$"
)
SECRET_CONTENT_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("private key header", re.compile(r"-----BEGIN (?:RSA |OPENSSH |EC |DSA |ENCRYPTED )?PRIVATE KEY-----")),
    ("GitHub token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{20,})\b")),
    ("AWS access key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
)
SECRET_SCAN_EXEMPT = {"scripts/check-docs.py", "tests/verification.sh"}
URL_RE = re.compile(r"https?://")
STRING_LIT_RE = re.compile(r'"(?:\\.|[^"\\])*"')
ALLOWED_MARKDOWN_FILES = {
    "AGENTS.md",
    "CLAUDE.md",
    "README.md",
}
SKILL_MD_RE = re.compile(r"^\.(?:agents|claude)/skills/[^/]+/SKILL\.md$")
AGENTS_MD_MAX_BYTES = 600
README_MD_MAX_BYTES = 4096
ZERO_GUI_CARGO_TOMLS = (
    "crates/strata-core/Cargo.toml",
    "crates/strata-priv-helper/Cargo.toml",
)
FORBIDDEN_GUI_DEPS = (
    "gpui",
    "strata-desktop",
    "gtk",
    "gdk",
    "webkit",
    "ashpd",
    "x11",
    "wayland",
)
PY_SCRIPT_FORBIDDEN: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("subprocess shell=True in script", re.compile(r"\bshell\s*=\s*True\b")),
    ("bare except: clause in script", re.compile(r"^\s*except\s*:", re.MULTILINE)),
)
RETIRED_TOKENS = ("strata-watch", "selfHeal", "runtimeAudit")
RETIRED_EXEMPT = {
    "modules/contract.nix",
    "scripts/check-docs.py",
    "tests/verification.sh",
}
UI_PREFIX = "crates/strata-desktop/src/ui/"
UI_FORBIDDEN_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("direct subprocess call in UI layer", re.compile(r"\b(?:std::process::Command|use\s+std::process\b)")),
    ("direct filesystem I/O in UI layer", re.compile(r"\b(?:std::fs::|use\s+std::fs\b)")),
    ("bare block div().child(...) wrapper in UI layer", re.compile(r"\bdiv\(\)\.child\(")),
)
RUST_ESCAPE_RE = re.compile(r"#!?\[(?:allow|expect|ignore)\b")
SHELL_ESCAPE_RE = re.compile(r"#\s*shellcheck\s+disable=")
PY_ESCAPE_RE = re.compile(r"#\s*(?:noqa\b|type:\s*ignore\b)")
ALLOWED_ESCAPES = {
    ("crates/strata-core/src/installer/disks.rs", "#[allow(unsafe_code)]"),
}
DEFAULT_RUST_PROD_BUDGET = 650
RUST_PROD_LINE_BUDGETS: dict[str, int] = {
    "crates/strata-core/src/installer/disks.rs": 666,
    "crates/strata-core/src/installer/mod.rs": 698,
    "crates/strata-core/src/installer/pipeline.rs": 1996,
    "crates/strata-core/src/lock.rs": 700,
    "crates/strata-core/src/schema.rs": 1239,
    "crates/strata-core/src/state.rs": 2475,
    "crates/strata-desktop/src/doctor.rs": 1289,
    "crates/strata-desktop/src/lifecycle.rs": 2218,
    "crates/strata-desktop/src/packages.rs": 1397,
    "crates/strata-desktop/src/theme.rs": 664,
    "crates/strata-desktop/src/ui/design_system.rs": 939,
    "crates/strata-desktop/src/ui/mod.rs": 1004,
    "crates/strata-desktop/src/ui/modals.rs": 756,
    "crates/strata-desktop/src/ui/page_installer.rs": 2076,
    "crates/strata-desktop/src/ui/page_packages.rs": 1589,
    "crates/strata-desktop/src/ui/page_security.rs": 736,
    "crates/strata-desktop/src/ui/page_settings.rs": 1253,
    "crates/strata-desktop/src/ui/text_input.rs": 1344,
    "crates/strata-desktop/src/ui/workers.rs": 662,
    "crates/strata-desktop/src/ui/workspace.rs": 2424,
    "crates/strata-priv-helper/src/main.rs": 943,
}


def skip_rust_braced_block(lines: list[str], start: int) -> int:
    text = "\n".join(lines[start:])
    depth = 0
    saw_open = False
    i = 0
    n = len(text)
    line_offset = 0
    while i < n:
        ch = text[i]
        if ch == "\n":
            line_offset += 1
            i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            if nl == -1:
                return len(lines)
            i = nl
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            if end == -1:
                return len(lines)
            line_offset += text.count("\n", i, end + 2)
            i = end + 2
            continue
        if (
            ch == "r"
            and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_"))
            and i + 1 < n
            and text[i + 1] in ('"', "#")
        ):
            j = i + 1
            while j < n and text[j] == "#":
                j += 1
            if j < n and text[j] == '"':
                hashes = j - (i + 1)
                close = '"' + ("#" * hashes)
                end = text.find(close, j + 1)
                if end == -1:
                    return len(lines)
                line_offset += text.count("\n", i, end + len(close))
                i = end + len(close)
                continue
        if ch == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    if j + 1 < n and text[j + 1] == "\n":
                        line_offset += 1
                    j += 2
                    continue
                if text[j] == "\n":
                    line_offset += 1
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            i = j
            continue
        if ch == "'":
            if i + 2 < n and text[i + 1] == "\\":
                end = text.find("'", i + 3)
                if end != -1 and end - i <= 8:
                    i = end + 1
                    continue
            elif i + 2 < n and text[i + 2] == "'":
                i += 3
                continue
        if ch == "{":
            depth += 1
            saw_open = True
        elif ch == "}" and saw_open:
            depth -= 1
            if depth == 0:
                return start + line_offset + 1
        i += 1
    return len(lines)


def rust_prod_lines(text: str) -> list[str]:
    lines = text.splitlines()
    prod: list[str] = []
    i = 0
    while i < len(lines):
        if lines[i].strip() == "#[cfg(test)]":
            j = i + 1
            while j < len(lines) and (not lines[j].strip() or lines[j].strip().startswith("#[")):
                j += 1
            if j < len(lines) and re.match(
                r"^(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{", lines[j].strip()
            ):
                i = skip_rust_braced_block(lines, j)
                continue
        prod.append(lines[i])
        i += 1
    return prod


def extract_rs_comment(line: str) -> str | None:
    stripped = line.strip()
    if stripped.startswith(("///", "//!")):
        return None
    if stripped.startswith("//"):
        return stripped
    no_strings = STRING_LIT_RE.sub('""', line)
    if "//" in no_strings:
        comment = no_strings.split("//", 1)[1]
        if not comment.startswith(("/", "!")):
            return "//" + comment
    if "/*" in no_strings:
        return "/*" + no_strings.split("/*", 1)[1]
    return None


def iter_added_diff_lines(
    root: pathlib.Path, pr: list[str] | None, pathspecs: list[str]
) -> list[tuple[str, str]]:
    revisions: list[list[str]] = [[], ["--cached"]]
    if pr:
        revisions.append([f"{pr[0]}...{pr[1]}"])
    seen: set[tuple[str, str]] = set()
    added: list[tuple[str, str]] = []
    for revision in revisions:
        args = ["diff", "-U0", *revision, "--", *pathspecs]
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
            item = (cur_file, line[1:])
            if item not in seen:
                seen.add(item)
                added.append(item)
    return added


def check_diff_rules(root: pathlib.Path, errors: list[str], pr: list[str] | None) -> None:
    for cur_file, text in iter_added_diff_lines(root, pr, ["*.rs", "*.sh", "*.py"]):
        stripped = text.strip()
        if cur_file.endswith(".rs"):
            comment = extract_rs_comment(text)
            if comment is not None and not URL_RE.search(comment):
                errors.append(f"{cur_file}: added non-URL comment '{comment[:72]}'")
            if RUST_ESCAPE_RE.search(stripped) and (cur_file, stripped) not in ALLOWED_ESCAPES:
                errors.append(f"{cur_file}: added lint/test escape hatch '{stripped[:72]}'")
        elif cur_file.endswith(".sh"):
            if SHELL_ESCAPE_RE.search(text):
                errors.append(f"{cur_file}: added shellcheck escape hatch '{stripped[:72]}'")
        elif cur_file.endswith(".py") and cur_file not in SECRET_SCAN_EXEMPT:
            if PY_ESCAPE_RE.search(text):
                errors.append(f"{cur_file}: added Python lint escape hatch '{stripped[:72]}'")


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


def check_secret_contents(root: pathlib.Path, rel: str, errors: list[str]) -> None:
    if rel in SECRET_SCAN_EXEMPT:
        return
    path = root / rel
    if not path.is_file() or path.stat().st_size > 2 * 1024 * 1024:
        return
    raw = path.read_bytes()
    if b"\x00" in raw[:4096]:
        return
    text = raw.decode("utf-8", errors="replace")
    for label, pattern in SECRET_CONTENT_PATTERNS:
        if pattern.search(text):
            errors.append(f"{rel}: contains forbidden {label}")


def check_retired_tokens(root: pathlib.Path, rel: str, errors: list[str]) -> None:
    if rel in RETIRED_EXEMPT or rel.startswith(("checks/", "tests/")):
        return
    if not rel.endswith((".md", ".nix", ".rs", ".sh", ".py")):
        return
    path = root / rel
    if not path.is_file():
        return
    text = path.read_text(encoding="utf-8", errors="replace")
    if rel.endswith(".rs"):
        text = "\n".join(rust_prod_lines(text))
    for token in RETIRED_TOKENS:
        if token in text:
            errors.append(f"{rel}: references retired token '{token}'")


def check_rust_invariants(root: pathlib.Path, rel: str, errors: list[str]) -> None:
    path = root / rel
    if not path.is_file():
        return
    text = path.read_text(encoding="utf-8", errors="replace")
    prod = rust_prod_lines(text)
    prod_text = "\n".join(prod)

    if rel.startswith(UI_PREFIX):
        for label, pattern in UI_FORBIDDEN_PATTERNS:
            if pattern.search(prod_text):
                errors.append(f"{rel}: {label}")

    budget = RUST_PROD_LINE_BUDGETS.get(rel, DEFAULT_RUST_PROD_BUDGET)
    if len(prod) > budget:
        errors.append(
            f"{rel}: {len(prod)} production lines exceeds {budget}-line ratchet budget (split into smaller modules)"
        )


def check_skill_duplication(root: pathlib.Path, errors: list[str]) -> None:
    agents = root / ".agents" / "skills"
    claude = root / ".claude" / "skills"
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


def check_zero_gui_crates(root: pathlib.Path, errors: list[str]) -> None:
    for rel in ZERO_GUI_CARGO_TOMLS:
        path = root / rel
        if not path.is_file():
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        for dep in FORBIDDEN_GUI_DEPS:
            if re.search(rf"^\s*{re.escape(dep)}[A-Za-z0-9_-]*\s*=", text, re.MULTILINE):
                errors.append(f"{rel}: zero-GUI crate cannot depend on '{dep}'")


def check_python_script_safety(root: pathlib.Path, rel: str, errors: list[str]) -> None:
    if not rel.startswith("scripts/") or not rel.endswith(".py") or rel in SECRET_SCAN_EXEMPT:
        return
    path = root / rel
    if not path.is_file():
        return
    text = path.read_text(encoding="utf-8", errors="replace")
    for label, pattern in PY_SCRIPT_FORBIDDEN:
        if pattern.search(text):
            errors.append(f"{rel}: {label}")


def check_agent_hooks(root: pathlib.Path, errors: list[str]) -> None:
    codex_dir = root / ".codex" / "hooks"
    claude_dir = root / ".claude" / "hooks"
    if not (codex_dir.is_dir() or claude_dir.is_dir()):
        return
    required = [
        ".codex/hooks/guard-bash.sh",
        ".codex/hooks/stop-verify.sh",
        ".claude/hooks/verify-before-stop.sh",
    ]
    for rel in required:
        hook = root / rel
        if not hook.is_file():
            errors.append(f"{rel}: missing required agent verification hook")
            continue
        if not os.access(hook, os.X_OK):
            errors.append(f"{rel}: hook must be executable")
        if rel.endswith(("stop-verify.sh", "verify-before-stop.sh")):
            content = hook.read_text(encoding="utf-8", errors="replace")
            if "scripts/verify.sh" not in content:
                errors.append(f"{rel}: stop hook must invoke scripts/verify.sh")
    claude_settings = root / ".claude" / "settings.json"
    if claude_settings.is_file():
        settings_text = claude_settings.read_text(encoding="utf-8", errors="replace")
        if "guard-bash.sh" not in settings_text:
            errors.append(".claude/settings.json: must wire PreToolUse guard-bash.sh hook")


def check_root(root: pathlib.Path, pr: list[str] | None = None) -> list[str]:
    errors: list[str] = []
    files = tracked_files(root)

    for rel in files:
        if SECRET_NAME_RE.search(rel):
            errors.append(f"{rel}: tracked secret or env filename is forbidden")
        check_secret_contents(root, rel, errors)
        check_retired_tokens(root, rel, errors)
        check_python_script_safety(root, rel, errors)
        if rel.endswith(".md"):
            if rel not in ALLOWED_MARKDOWN_FILES and not SKILL_MD_RE.match(rel):
                errors.append(
                    f"{rel}: unsolicited markdown file (encode rules in code/checks or allowlist in scripts/check-docs.py)"
                )
            check_links(root, rel, errors)
        elif rel.endswith(".rs"):
            check_rust_invariants(root, rel, errors)

    claude_md = root / "CLAUDE.md"
    if claude_md.is_file() and claude_md.stat().st_size > 200:
        errors.append(
            f"CLAUDE.md: {claude_md.stat().st_size} B exceeds 200 B pointer limit"
        )

    agents_md = root / "AGENTS.md"
    if agents_md.is_file() and agents_md.stat().st_size > AGENTS_MD_MAX_BYTES:
        errors.append(
            f"AGENTS.md: {agents_md.stat().st_size} B exceeds {AGENTS_MD_MAX_BYTES} B prose limit"
        )

    readme_md = root / "README.md"
    if readme_md.is_file() and readme_md.stat().st_size > README_MD_MAX_BYTES:
        errors.append(
            f"README.md: {readme_md.stat().st_size} B exceeds {README_MD_MAX_BYTES} B prose limit"
        )

    for name in ("AGENTS.md", "RELIABILITY.md"):
        p = root / name
        if not p.is_file():
            continue
        content = p.read_text(encoding="utf-8", errors="replace")
        for token in RETIRED_TOKENS:
            if token in content and f"{name}: references retired token '{token}'" not in errors:
                errors.append(f"{name}: references retired token '{token}'")

    check_zero_gui_crates(root, errors)
    check_skill_duplication(root, errors)
    check_agent_hooks(root, errors)
    check_diff_rules(root, errors, pr)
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
