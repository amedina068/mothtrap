"""The cases, their targets, and the pinned versions.

A case is a folder in compat/cases with a case.json. A case with a "matrix"
runs once for each combination of the matrix values (a target). Each target
gets its own Mothtrap project, so that its issues and counts are separate.
"""

from __future__ import annotations

import itertools
import json
import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any


@dataclass
class Pin:
    ecosystem: str
    package: str
    version: str
    cases: list[str]


def parse_versions(text: str) -> list[Pin]:
    pins = []
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        ecosystem, package, version, *cases = line.split()
        pins.append(Pin(ecosystem, package, version, cases))
    return pins


def _normalize_pypi(name: str) -> str:
    return re.sub(r"[-_.]+", "-", name).lower()


def locked_version(folder: Path, ecosystem: str, package: str) -> str | None:
    """The version of a package in the lock file of a case folder.

    The docker ecosystem reads a Dockerfile: an image (php:8.4.27-cli-trixie),
    a package that the Dockerfile installs (brotli==1.2.1), or the skeleton of
    composer create-project (laravel/laravel:13.11.0).
    """
    if ecosystem == "composer":
        path = folder / "composer.lock"
        if not path.is_file():
            return None
        data = json.loads(path.read_text())
        for item in data.get("packages", []) + data.get("packages-dev", []):
            if item.get("name") == package:
                return str(item.get("version", "")).lstrip("v")
        return None
    if ecosystem == "npm":
        path = folder / "package-lock.json"
        if not path.is_file():
            return None
        data = json.loads(path.read_text())
        item = data.get("packages", {}).get(f"node_modules/{package}")
        return item.get("version") if item else None
    if ecosystem == "pypi":
        path = folder / "requirements.txt"
        if not path.is_file():
            return None
        wanted = _normalize_pypi(package)
        for line in path.read_text().splitlines():
            match = re.match(r"^\s*([A-Za-z0-9_.\-]+)(\[[^\]]*\])?==([^\s;\\]+)", line)
            if match and _normalize_pypi(match.group(1)) == wanted:
                return match.group(3)
        return None
    if ecosystem == "docker":
        path = folder if folder.is_file() else folder / "Dockerfile"
        if not path.is_file():
            return None
        pattern = rf"(?<![\w./-]){re.escape(package)}(?:==|:)([0-9v][^\s'\"]*)"
        match = re.search(pattern, path.read_text())
        return match.group(1) if match else None
    raise ValueError(f"Unknown ecosystem {ecosystem!r} in versions.lock.")


@dataclass
class Case:
    name: str
    sdk: str
    folder: Path
    kind: str = "container"
    protocol: str = "sentry"
    scenarios: list[dict[str, Any]] = field(default_factory=list)
    rate_limit: bool = False
    matrix: dict[str, list[str]] = field(default_factory=dict)
    rate_limit_on: dict[str, str] = field(default_factory=dict)
    sdk_scenarios: dict[str, list[dict[str, Any]]] = field(default_factory=dict)
    sdk_names: dict[str, str] = field(default_factory=dict)
    # A known SDK that does not read Retry-After: the reason, with the evidence.
    # A matrix case can give a map of SDK name to reason.
    sdk_ignores_retry_after: str | dict[str, str] = ""
    timeout: int = 600

    @classmethod
    def from_dict(cls, data: dict[str, Any], folder: Path) -> "Case":
        known = {f for f in cls.__dataclass_fields__ if f != "folder"}
        unknown = set(data) - known - {"$comment"}
        if unknown:
            raise ValueError(f"{folder}/case.json has unknown keys: {', '.join(sorted(unknown))}")
        return cls(folder=folder, **{k: v for k, v in data.items() if k in known})


@dataclass
class Target:
    id: str
    tag: str
    case: Case
    mode: str
    axes: dict[str, str]
    scenarios: list[dict[str, Any]]
    rate_limit: bool
    sdk: str
    sdk_gap: str = ""


def load_cases(folder: Path) -> list[Case]:
    cases = []
    for path in sorted(folder.glob("*/case.json")):
        if path.parent.name.startswith("_"):
            continue
        cases.append(Case.from_dict(json.loads(path.read_text()), path.parent))
    return cases


def expand(case: Case) -> list[Target]:
    if not case.matrix:
        gap = case.sdk_ignores_retry_after if isinstance(case.sdk_ignores_retry_after, str) else ""
        return [Target(case.name, case.name, case, "plain", {}, case.scenarios, case.rate_limit, case.sdk, gap)]
    axes = list(case.matrix)
    targets = []
    for values in itertools.product(*(case.matrix[a] for a in axes)):
        combo = dict(zip(axes, values))
        sdk_key = combo.get("sdk", "")
        scenarios = case.sdk_scenarios.get(sdk_key, case.scenarios)
        limited = case.rate_limit or bool(case.rate_limit_on)
        if case.rate_limit_on:
            limited = all(combo.get(k) == v for k, v in case.rate_limit_on.items())
        targets.append(
            Target(
                id="/".join([case.name, *values]),
                tag=".".join([case.name, *values]),
                case=case,
                mode=combo.get("variant", "plain"),
                axes=combo,
                scenarios=scenarios,
                rate_limit=limited,
                sdk=case.sdk_names.get(sdk_key, sdk_key or case.sdk),
                sdk_gap=(
                    case.sdk_ignores_retry_after.get(sdk_key, "")
                    if isinstance(case.sdk_ignores_retry_after, dict)
                    else case.sdk_ignores_retry_after
                ),
            )
        )
    return targets


def select(targets: list[Target], filters: list[str]) -> list[Target]:
    """A filter is a case name or the start of a target id (browser/sentry-vue)."""
    if not filters:
        return targets
    return [t for t in targets if any(t.id == f or t.id.startswith(f.rstrip("/") + "/") for f in filters)]
