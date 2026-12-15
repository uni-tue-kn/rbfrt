#!/usr/bin/env python3
"""Version and changelog tooling for the rbfrt release automation.

See .github/RELEASING.md for the overall flow. Subcommands:

  version       Print the package version from Cargo.toml (or --file, '-' for stdin).
  add-entries   Record a merged pull request under "## [Unreleased]" in CHANGELOG.md.
  prepare       Bump the version and promote the unreleased changelog entries.
  notes         Print the changelog body of one version (release notes).

The tool only edits files in the working directory; committing and pushing is
left to the workflows.
"""

from __future__ import annotations

import argparse
import datetime
import json
import os
import re
import sys
from pathlib import Path

CHANGELOG = Path("CHANGELOG.md")
CARGO_TOML = Path("Cargo.toml")
README = Path("README.md")

UNRELEASED = "Unreleased"
# Keep a Changelog categories first, then the automated ones, then anything else.
SUBSECTION_ORDER = [
    "Added",
    "Changed",
    "Deprecated",
    "Removed",
    "Fixed",
    "Security",
    "Dependencies",
    "CI",
]
EMPTY_RELEASE_ENTRY = "- Maintenance release without user-facing changes."

HEADER_RE = re.compile(r"^## \[(?P<name>[^\]]+)\](?:\s+-\s+(?P<date>\S+))?\s*$")
SEMVER_RE = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")
PACKAGE_VERSION_RE = re.compile(
    r'^\[package\][ \t]*$.*?^version[ \t]*=[ \t]*"(?P<version>[^"]+)"',
    re.MULTILINE | re.DOTALL,
)
DEP_ENTRY_RE = re.compile(
    r"^- Bump `(?P<name>[^`]+)`(?: from (?P<old>\S+))? to (?P<new>\S+?)"
    r"(?: \((?P<refs>.+)\))?$"
)


def die(message: str) -> None:
    print(f"release_tool: {message}", file=sys.stderr)
    sys.exit(1)


# --------------------------------------------------------------------------
# Versions


def version_key(version: str) -> tuple[int, int, int]:
    match = SEMVER_RE.match(version)
    if not match:
        die(f"'{version}' is not a MAJOR.MINOR.PATCH version")
    return tuple(int(part) for part in match.groups())  # type: ignore[return-value]


def bump_version(version: str, bump: str) -> str:
    major, minor, patch = version_key(version)
    if bump == "major":
        return f"{major + 1}.0.0"
    if bump == "minor":
        return f"{major}.{minor + 1}.0"
    if bump == "patch":
        return f"{major}.{minor}.{patch + 1}"
    die(f"unsupported bump '{bump}'")
    return ""


def cargo_version(text: str) -> str:
    match = PACKAGE_VERSION_RE.search(text)
    if not match:
        die("no [package] version found in Cargo.toml")
    return match.group("version")


def set_cargo_version(text: str, version: str) -> str:
    match = PACKAGE_VERSION_RE.search(text)
    if not match:
        die("no [package] version found in Cargo.toml")
    start, end = match.span("version")
    return text[:start] + version + text[end:]


# --------------------------------------------------------------------------
# Changelog model


def trim(lines: list[str]) -> list[str]:
    start, end = 0, len(lines)
    while start < end and not lines[start].strip():
        start += 1
    while end > start and not lines[end - 1].strip():
        end -= 1
    return lines[start:end]


class Section:
    def __init__(self, header: str, body: list[str]):
        self.header = header
        self.body = body
        match = HEADER_RE.match(header)
        self.name = match.group("name") if match else None

    @classmethod
    def new(cls, name: str, date: str | None, body: list[str]) -> "Section":
        header = f"## [{name}]" + (f" - {date}" if date else "")
        return cls(header, body)

    @property
    def is_unreleased(self) -> bool:
        return (self.name or "").lower() == UNRELEASED.lower()

    @property
    def is_version(self) -> bool:
        return bool(self.name and SEMVER_RE.match(self.name))


class Changelog:
    def __init__(self, preamble: list[str], sections: list[Section]):
        self.preamble = preamble
        self.sections = sections

    @classmethod
    def parse(cls, text: str) -> "Changelog":
        preamble: list[str] = []
        sections: list[Section] = []
        for line in text.splitlines():
            if line.startswith("## "):
                sections.append(Section(line.rstrip(), []))
            elif sections:
                sections[-1].body.append(line)
            else:
                preamble.append(line)
        if sum(section.is_unreleased for section in sections) > 1:
            die("CHANGELOG.md contains more than one Unreleased section")
        return cls(preamble, sections)

    @classmethod
    def load(cls) -> "Changelog":
        if not CHANGELOG.exists():
            die(f"{CHANGELOG} does not exist")
        return cls.parse(CHANGELOG.read_text(encoding="utf-8"))

    def render(self) -> str:
        out = trim(self.preamble)
        for section in self.sections:
            if out:
                out.append("")
            out.append(section.header)
            body = trim(section.body)
            if body:
                out.append("")
                out.extend(body)
        return "\n".join(out) + "\n"

    def save(self) -> None:
        CHANGELOG.write_text(self.render(), encoding="utf-8")

    def find(self, name: str) -> Section | None:
        for section in self.sections:
            if section.name == name:
                return section
        return None

    def unreleased(self) -> Section:
        for section in self.sections:
            if section.is_unreleased:
                return section
        section = Section.new(UNRELEASED, None, [])
        self.sections.insert(0, section)
        return section


# --------------------------------------------------------------------------
# Section bodies


def split_subsections(body: list[str]) -> list[tuple[str | None, list[str]]]:
    """Split a section body into (### title or None, lines) pairs."""
    parts: list[list] = [[None, []]]
    for line in body:
        if line.startswith("### "):
            parts.append([line[4:].strip(), []])
        else:
            parts[-1][1].append(line)
    return [(title, trim(lines)) for title, lines in parts if title is not None or trim(lines)]


def dep_entry(name: str, old: str | None, new: str, refs: str | None) -> str:
    line = f"- Bump `{name}`"
    if old:
        line += f" from {old}"
    line += f" to {new}"
    if refs:
        line += f" ({refs})"
    return line


def consolidate_dependency_entries(lines: list[str]) -> list[str]:
    """Fold repeated bumps of one dependency into a single from/to entry.

    Entries are expected in chronological order, which is how they are written.
    """
    out: list[str] = []
    position: dict[str, int] = {}
    for line in lines:
        match = DEP_ENTRY_RE.match(line)
        if not match:
            out.append(line)
            continue
        name = match.group("name")
        if name not in position:
            position[name] = len(out)
            out.append(line)
            continue
        earlier = DEP_ENTRY_RE.match(out[position[name]])
        assert earlier is not None
        refs = [r for r in (earlier.group("refs"), match.group("refs")) if r]
        out[position[name]] = dep_entry(
            name,
            earlier.group("old") or match.group("old"),
            match.group("new"),
            ", ".join(refs) or None,
        )
    return out


def merge_bodies(*bodies: list[str]) -> list[str]:
    """Merge section bodies (oldest first), combining equal ### subsections."""
    merged: dict[str | None, list[str]] = {}
    for body in bodies:
        for title, lines in split_subsections(body):
            merged.setdefault(title, []).extend(lines)

    def order(title: str | None) -> int:
        if title is None:
            return -1
        if title in SUBSECTION_ORDER:
            return SUBSECTION_ORDER.index(title)
        return len(SUBSECTION_ORDER)

    out: list[str] = []
    for title in sorted(merged, key=order):  # sorted() is stable for unknown titles
        lines = consolidate_dependency_entries(merged[title])
        if not lines:
            continue
        if out:
            out.append("")
        if title is not None:
            out.extend([f"### {title}", ""])
        out.extend(lines)
    return out


# --------------------------------------------------------------------------
# Commands


def cmd_version(args: argparse.Namespace) -> None:
    if args.file == "-":
        text = sys.stdin.read()
    else:
        text = Path(args.file).read_text(encoding="utf-8")
    print(cargo_version(text))


def cmd_add_entries(args: argparse.Namespace) -> None:
    """Record a merged (Dependabot) pull request in the Unreleased section."""
    ref = f"[#{args.pr}]({args.url})"
    changelog = Changelog.load()
    if ref in CHANGELOG.read_text(encoding="utf-8"):
        print(f"PR #{args.pr} is already recorded in {CHANGELOG}.")
        return

    raw = os.environ.get("DEPENDENCIES_JSON", "").strip()
    try:
        dependencies = json.loads(raw) if raw else []
    except json.JSONDecodeError:
        dependencies = []

    by_section: dict[str, list[str]] = {}
    for dependency in dependencies:
        name = dependency.get("dependencyName")
        new = dependency.get("newVersion")
        if not name or not new:
            continue
        # Crate names cannot contain '/', GitHub Actions always do (owner/repo).
        section = "CI" if "/" in name else "Dependencies"
        by_section.setdefault(section, []).append(
            dep_entry(name, dependency.get("prevVersion") or None, new, ref)
        )
    if not by_section:
        title = " ".join(args.title.split())
        by_section[args.fallback_section] = [f"- {title} ({ref})"]

    additions: list[str] = []
    for section, entries in by_section.items():
        additions.extend([f"### {section}", *entries])

    unreleased = changelog.unreleased()
    unreleased.body = merge_bodies(unreleased.body, additions)
    changelog.save()
    print("\n".join(additions))


def cmd_prepare(args: argparse.Namespace) -> None:
    """Bump Cargo.toml/README and move pending changelog entries to the release.

    Pending entries are the Unreleased section plus sections for versions above
    the released one (left behind by an earlier release PR that was not merged,
    or written by hand). The new version is the larger of the requested bump of
    the released version and a version already set on this branch.
    """
    released = args.released_version
    cargo_text = CARGO_TOML.read_text(encoding="utf-8")
    current = cargo_version(cargo_text)
    if version_key(current) < version_key(released):
        die(f"Cargo.toml version {current} is older than the released {released}")

    target = bump_version(released, args.bump)
    if version_key(current) > version_key(target):
        target = current

    changelog = Changelog.load()
    changelog.unreleased()  # make sure one exists, so its position is known
    pending = [
        section
        for section in changelog.sections
        if section.is_unreleased
        or (section.is_version and version_key(section.name) > version_key(released))
    ]
    # Oldest first, so dependency bumps fold into one from/to entry correctly.
    ordered = sorted(
        (s for s in pending if s.is_version), key=lambda s: version_key(s.name)
    ) + [s for s in pending if s.is_unreleased]
    body = merge_bodies(*(section.body for section in ordered)) or [EMPTY_RELEASE_ENTRY]

    index = min(changelog.sections.index(section) for section in pending)
    changelog.sections = [s for s in changelog.sections if s not in pending]
    changelog.sections[index:index] = [
        Section.new(UNRELEASED, None, []),
        Section.new(target, args.date, body),
    ]
    changelog.save()

    CARGO_TOML.write_text(set_cargo_version(cargo_text, target), encoding="utf-8")

    if README.exists() and current != target:
        readme = README.read_text(encoding="utf-8")
        updated = readme.replace(f"badge/v-{current}-", f"badge/v-{target}-")
        updated = updated.replace(f'rbfrt = {{ version = "{current}"', f'rbfrt = {{ version = "{target}"')
        updated = updated.replace(f'rbfrt = "{current}"', f'rbfrt = "{target}"')
        if updated == readme:
            print(f"release_tool: README.md does not mention {current}", file=sys.stderr)
        README.write_text(updated, encoding="utf-8")

    print(target)


def cmd_notes(args: argparse.Namespace) -> None:
    section = Changelog.load().find(args.version)
    if section is None:
        die(f"CHANGELOG.md has no section for {args.version}")
    body = trim(section.body)
    if not body:
        die(f"the CHANGELOG.md section for {args.version} is empty")
    print("\n".join(body))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)

    version = commands.add_parser("version", help="print the Cargo.toml package version")
    version.add_argument("--file", default=str(CARGO_TOML), help="Cargo.toml to read, '-' for stdin")
    version.set_defaults(func=cmd_version)

    add = commands.add_parser("add-entries", help="record a merged PR under Unreleased")
    add.add_argument("--pr", required=True, type=int)
    add.add_argument("--url", required=True)
    add.add_argument("--title", required=True, help="used when no dependency metadata is given")
    add.add_argument("--fallback-section", default="Dependencies")
    add.set_defaults(func=cmd_add_entries)

    prepare = commands.add_parser("prepare", help="bump the version and promote Unreleased")
    prepare.add_argument("--released-version", required=True, help="version currently on main")
    prepare.add_argument("--bump", choices=["patch", "minor", "major"], default="patch")
    prepare.add_argument(
        "--date",
        default=datetime.datetime.now(datetime.timezone.utc).date().isoformat(),
    )
    prepare.set_defaults(func=cmd_prepare)

    notes = commands.add_parser("notes", help="print the changelog body of a version")
    notes.add_argument("--version", required=True)
    notes.set_defaults(func=cmd_notes)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
