#!/usr/bin/env python3
"""Changelog fragment tooling — validate, check, build (Financial World Model).

Repo maintenance script; stdlib only (Python >= 3.11 for tomllib). Not part of
any codebase — the convention it enforces lives in AGENTS.md
("Changelog & versioning"), technical_document.md §10.1, and
changelog.d/README.md.

Subcommands
-----------
validate                       Schema-validate every fragment under changelog.d/<area>/.
check [--base REF | --files a,b]
                               Enforce the fragment-presence rule for a diff.
build --part AREA --version V  Render AREA fragments into <AREA>/CHANGELOG.md, then consume
                               (delete) them. Options: --date, --dry-run.
build --stack --version V      Render the root CHANGELOG.md stack digest. Consumes
                               changelog.d/repo/ and COPIES (never deletes) breaking
                               entries from the component areas. Options: --parts, --date,
                               --dry-run.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tomllib
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CD = ROOT / "changelog.d"

AREAS = ("engine", "exchange", "harness", "benchmark", "repo")
COMPONENT_AREAS = ("engine", "exchange", "harness", "benchmark")
TYPES = ("added", "changed", "deprecated", "removed", "fixed", "security")

FRAGMENT_RE = re.compile(r"^(?P<stem>\d+|[a-z][a-z0-9-]*)\.(?P<type>[a-z]+)\.toml$")

# check(): changed-path prefix -> required fragment area.
AREA_PREFIXES = {
    "engine/": "engine",
    "exchange/": "exchange",
    "harness/": "harness",
    "benchmark/": "benchmark",
    "config/": "repo",
    "scripts/": "repo",
    "scorecards/": "repo",
}
EXEMPT_PREFIXES = (".github/", "runs/", ".pi/")
EXEMPT_FILES = {".gitignore", "LICENSE"}

# Lockfiles are exempt from the presence check: a pure dependency version bump
# (e.g. a dependabot security PR) is not a user-facing behavior change. Mixed
# PRs still require fragments for their non-lockfile changes.
LOCKFILES = frozenset(
    {
        "package-lock.json",
        "pnpm-lock.yaml",
        "yarn.lock",
        "Cargo.lock",
        "poetry.lock",
        "uv.lock",
    }
)


def _rel(path: Path) -> str:
    try:
        return str(path.relative_to(ROOT))
    except ValueError:
        return str(path)


def _is_exempt(path: str) -> bool:
    if path in EXEMPT_FILES or path.startswith(EXEMPT_PREFIXES):
        return True
    # Markdown outside benchmark/ is editorial (root/part CHANGELOG.md included).
    # benchmark/README.md is the rubric mirror — spec content, never exempt.
    return path.endswith(".md") and not path.startswith("benchmark/")


def _is_lockfile(path: str) -> bool:
    return path.rsplit("/", 1)[-1] in LOCKFILES


def load_fragment(path: Path) -> tuple[dict | None, list[str]]:
    """Validate one fragment file; return (fragment, errors)."""
    errors: list[str] = []
    match = FRAGMENT_RE.match(path.name)
    if match is None:
        errors.append(
            f"{_rel(path)}: filename must be <PR-number-or-slug>.<type>.toml "
            f"with type in {TYPES}"
        )
        return None, errors
    stem, fname_type = match.group("stem"), match.group("type")

    try:
        with path.open("rb") as fh:
            data = tomllib.load(fh)
    except (tomllib.TOMLDecodeError, OSError) as exc:
        errors.append(f"{_rel(path)}: unreadable/invalid TOML — {exc}")
        return None, errors

    known = {"pr", "type", "breaking", "area", "note", "refs"}
    for key in sorted(set(data) - known):
        errors.append(f"{_rel(path)}: unknown key '{key}' (deny-by-default schema)")
    for key in ("type", "note"):
        if key not in data:
            errors.append(f"{_rel(path)}: missing required key '{key}'")
    if errors:
        return None, errors

    pr, ftype, note = data.get("pr"), data["type"], data["note"]
    if ftype not in TYPES:
        errors.append(f"{_rel(path)}: type must be one of {TYPES}")
    if fname_type != ftype:
        errors.append(f"{_rel(path)}: filename type '{fname_type}' != field type '{ftype}'")
    if pr is not None and (isinstance(pr, bool) or not isinstance(pr, int)):
        errors.append(f"{_rel(path)}: 'pr' must be an integer (omit the key for orphan fragments)")
    if stem.isdigit():
        if pr is None:
            errors.append(f"{_rel(path)}: numeric filename stem '{stem}' requires a 'pr' field")
        elif pr != int(stem):
            errors.append(f"{_rel(path)}: numeric filename stem '{stem}' != pr {pr}")
    if not isinstance(note, str) or not note.strip():
        errors.append(f"{_rel(path)}: 'note' must be a non-empty string")
    breaking = data.get("breaking", False)
    if not isinstance(breaking, bool):
        errors.append(f"{_rel(path)}: 'breaking' must be a boolean")
    area = data.get("area", "")
    if not isinstance(area, str):
        errors.append(f"{_rel(path)}: 'area' must be a string")
    refs = data.get("refs", [])
    if not isinstance(refs, list) or not all(isinstance(r, str) for r in refs):
        errors.append(f"{_rel(path)}: 'refs' must be a list of strings")

    if errors:
        return None, errors
    fragment = {
        "pr": pr,
        "type": ftype,
        "breaking": breaking,
        "area": area,
        "note": " ".join(note.split()),
        "refs": refs,
    }
    return fragment, []


def iter_fragments(area: str):
    directory = CD / area
    if not directory.is_dir():
        return
    for path in sorted(directory.glob("*.toml")):
        yield path


def _load_all(area: str) -> tuple[list[tuple[dict, Path]], list[str]]:
    """Load + validate every fragment in one area; return ([(fragment, path)], errors)."""
    fragments: list[tuple[dict, Path]] = []
    errors: list[str] = []
    for path in iter_fragments(area):
        fragment, errs = load_fragment(path)
        errors.extend(errs)
        if fragment is not None:
            fragments.append((fragment, path))
    return fragments, errors


def _report_errors(errors: list[str]) -> None:
    for message in errors:
        print(f"ERROR  {message}", file=sys.stderr)


def _entry_line(fragment: dict, prefix: str | None = None) -> str:
    note = fragment["note"]
    if fragment["area"]:
        note = f"**{fragment['area']}** — {note}"
    if prefix:
        note = f"**{prefix}** — {note}"
    tail: list[str] = []
    if fragment["pr"] is not None:
        tail.append(f"#{fragment['pr']}")
    tail.extend(fragment["refs"])
    attribution = f" ({'; '.join(tail)})" if tail else ""
    return f"- {note}{attribution}"


def _render_body(fragments: list[dict]) -> list[str]:
    """Keep-a-Changelog body: breaking lifted to the top, then fixed type order."""
    lines: list[str] = []
    breaking = [f for f in fragments if f["breaking"]]
    if breaking:
        lines += ["### Breaking changes", ""]
        lines += [_entry_line(f) for f in breaking]
        lines.append("")
    for ftype in TYPES:
        entries = [f for f in fragments if f["type"] == ftype and not f["breaking"]]
        if entries:
            lines += [f"### {ftype.capitalize()}", ""]
            lines += [_entry_line(f) for f in entries]
            lines.append("")
    while lines and lines[-1] == "":
        lines.pop()
    return lines


def _render_version_section(version: str, day: str, fragments: list[dict]) -> str:
    body = _render_body(fragments)
    return "\n".join([f"## [{version}] - {day}", ""] + body) + "\n"


def _prepend_section(target: Path, section: str, dry_run: bool) -> None:
    """Insert a version section below [Unreleased] and above older releases."""
    content = target.read_text(encoding="utf-8") if target.exists() else ""
    marker = re.search(r"^## \[(?!Unreleased)", content, re.MULTILINE)
    if marker:
        updated = content[: marker.start()] + section + "\n" + content[marker.start():]
    else:
        updated = content.rstrip("\n") + "\n\n" + section
    if dry_run:
        print(section)
        print(f"[dry-run] would update {_rel(target)}")
        return
    target.write_text(updated, encoding="utf-8")
    print(f"updated {_rel(target)}")


def cmd_validate(_args: argparse.Namespace) -> int:
    total, errors = 0, []
    for area in AREAS:
        for path in iter_fragments(area):
            total += 1
            _fragment, errs = load_fragment(path)
            errors.extend(errs)
    if errors:
        _report_errors(errors)
        print(f"FAIL — {len(errors)} problem(s) across {total} fragment(s).", file=sys.stderr)
        return 1
    print(f"OK — {total} fragment(s) valid.")
    return 0


def _git(*cmd: str) -> str:
    result = subprocess.run(("git", *cmd), capture_output=True, text=True, cwd=ROOT, check=False)
    if result.returncode != 0:
        raise SystemExit(f"git {' '.join(cmd)} failed: {result.stderr.strip()}")
    return result.stdout


def cmd_check(args: argparse.Namespace) -> int:
    if args.skip:
        print("OK — presence check skipped (skip-changelog).")
        return 0
    if args.files is not None:
        changed = [f.strip() for f in args.files.split(",") if f.strip()]
        added = [f.strip() for f in (args.added_fragments or "").split(",") if f.strip()]
    elif args.base:
        changed = _git("diff", "--name-only", f"{args.base}...HEAD").split()
        added = _git(
            "diff", "--name-only", "--diff-filter=A", f"{args.base}...HEAD", "--", "changelog.d/"
        ).split()
    else:
        print("ERROR  check requires --base REF or --files a,b,c", file=sys.stderr)
        return 2

    affected: set[str] = set()
    saw_lockfile = False
    for path in changed:
        if path.startswith("changelog.d/"):
            continue  # fragment edits never require fragments
        if _is_exempt(path):
            continue
        if _is_lockfile(path):
            saw_lockfile = True
            continue
        for prefix, area in AREA_PREFIXES.items():
            if path.startswith(prefix):
                affected.add(area)
                break
        else:
            affected.add("repo")  # unmapped non-exempt change (e.g. docker-compose.yml)

    if not affected:
        if saw_lockfile:
            print("OK — lockfile-only change; no fragment required (pure dependency bumps).")
        else:
            print("OK — no non-exempt changes; no fragment required.")
        return 0

    missing = [
        area
        for area in AREAS
        if area in affected and not any(f.startswith(f"changelog.d/{area}/") for f in added)
    ]
    if missing:
        print("FAIL — fragment check: these changed areas have no new fragment:", file=sys.stderr)
        for area in missing:
            print(f"  changelog.d/{area}/<PR>.<type>.toml", file=sys.stderr)
        print(
            "Docs-only, .github-only, and lockfile-only PRs are exempt; "
            "the skip-changelog label overrides.",
            file=sys.stderr,
        )
        return 1
    print(f"OK — new fragment present for: {', '.join(sorted(affected))}.")
    return 0


def cmd_build(args: argparse.Namespace) -> int:
    day = args.date or date.today().isoformat()

    if args.part:
        fragments, errors = _load_all(args.part)
        if errors:
            _report_errors(errors)
            return 1
        if not fragments:
            print(f"OK — nothing to build for '{args.part}' (no fragments).")
            return 0
        section = _render_version_section(args.version, day, [f for f, _ in fragments])
        _prepend_section(ROOT / args.part / "CHANGELOG.md", section, dry_run=args.dry_run)
        if not args.dry_run:
            for _fragment, path in fragments:
                path.unlink()
            print(f"consumed {len(fragments)} fragment(s) from changelog.d/{args.part}/")
        return 0

    # --stack: root digest. Breaking entries are copied (component tags still
    # consume them); repo/ fragments are consumed here.
    pulled: list[tuple[dict, str]] = []
    pending: dict[str, int] = {}
    for area in COMPONENT_AREAS:
        fragments, errors = _load_all(area)
        if errors:
            _report_errors(errors)
            return 1
        if fragments:
            pending[area] = len(fragments)
        pulled += [(f, area) for f, _ in fragments if f["breaking"]]

    repo_fragments, errors = _load_all("repo")
    if errors:
        _report_errors(errors)
        return 1

    lines: list[str] = [
        f"## [{args.version}] - {day}",
        "",
        "> Stack release — digest of shipped component versions and repo-level changes.",
        "> Per-part detail lives in the component changelogs.",
        "",
        "### Parts in this release",
        "",
    ]
    if args.parts:
        pairs = [kv.split("=", 1) for kv in args.parts.split(",") if "=" in kv]
        lines += [f"- **{name.strip()}** {version.strip()}" for name, version in pairs]
    else:
        lines.append("- (not provided — re-run with --parts engine=engine-vX.Y.Z,...)")
    lines.append("")

    if pulled:
        lines += ["### Breaking changes (pulled through)", ""]
        lines += [_entry_line(f, prefix=area) for f, area in pulled]
        lines.append("")
    if repo_fragments:
        lines += ["### Repo-level changes", ""]
        lines += _render_body([f for f, _ in repo_fragments])
        lines.append("")
    while lines and lines[-1] == "":
        lines.pop()

    _prepend_section(ROOT / "CHANGELOG.md", "\n".join(lines) + "\n", dry_run=args.dry_run)
    if not args.dry_run:
        for _fragment, path in repo_fragments:
            path.unlink()
        print("consumed changelog.d/repo/ fragments (breaking entries copied, not consumed)")
    if pending:
        print(f"note — components with unreleased fragments: {pending}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Changelog fragment tooling (validate / check / build).",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=__doc__,
    )
    sub = parser.add_subparsers(dest="command", required=True)

    sub.add_parser("validate", help="schema-validate all fragments")

    checker = sub.add_parser("check", help="fragment-presence check for a diff")
    checker.add_argument("--base", help="base ref for a three-dot diff (e.g. origin/main)")
    checker.add_argument("--files", help="comma-separated changed files (overrides git)")
    checker.add_argument("--added-fragments", help="comma-separated added changelog.d/ paths")
    checker.add_argument("--skip", action="store_true", help="skip-changelog label override")

    builder = sub.add_parser("build", help="render + consume fragments")
    mode = builder.add_mutually_exclusive_group(required=True)
    mode.add_argument("--part", choices=COMPONENT_AREAS, help="consume one component's fragments")
    mode.add_argument("--stack", action="store_true", help="render the root CHANGELOG.md digest")
    builder.add_argument(
        "--version", required=True, help="version label, e.g. engine-v0.2.0 or v0.1.0"
    )
    builder.add_argument("--date", help="release date YYYY-MM-DD (default: today)")
    builder.add_argument(
        "--parts", help="stack only: engine=engine-v0.2.0,exchange=exchange-v0.1.0,..."
    )
    builder.add_argument("--dry-run", action="store_true", help="print without writing/deleting")

    args = parser.parse_args(argv)
    handlers = {"validate": cmd_validate, "check": cmd_check, "build": cmd_build}
    return handlers[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
