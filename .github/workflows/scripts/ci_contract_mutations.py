"""Mutation testing workflow and Rust symbol reference contract checks."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import re
import runpy
import sys


def _load_workflow_yaml():
    if "workflow_yaml" in sys.modules:
        return sys.modules["workflow_yaml"]
    path = Path(__file__).resolve().with_name("workflow_yaml.py")
    spec = importlib.util.spec_from_file_location("workflow_yaml", path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load workflow_yaml from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_YAML = _load_workflow_yaml()
CLI_ROOT = Path(__file__).resolve().parents[3] / "cli"
RUN_MUTATIONS = Path(__file__).resolve().with_name("run-mutations.py")


def check_mutation(workflow: str) -> None:
    """Validate mutation.yml triggers, permissions, sharding, and failure reporting."""
    _YAML.check_checkout_steps(workflow, "mutation.yml")
    parsed = _YAML.parse_workflow(workflow, "mutation.yml")
    jobs = parsed["jobs"]
    assert isinstance(jobs, dict)
    if jobs.keys() != {"select", "mutation", "mutation-windows", "mutation-results"}:
        raise ValueError("unexpected mutation workflow jobs")
    triggers = parsed.get("on")
    if not isinstance(triggers, dict):
        raise ValueError("mutation workflow must define triggers")
    for forbidden in ("push", "pull_request", "workflow_run", "schedule"):
        if forbidden in triggers:
            raise ValueError("mutation testing must run on demand via workflow_dispatch only")
    if "workflow_dispatch" not in triggers:
        raise ValueError("mutation workflow is missing workflow_dispatch")
    run_name = parsed.get("run-name")
    if (
        not isinstance(run_name, str)
        or "inputs.mutation_base" not in run_name
        or "Mutation Testing (baseline)" not in run_name
    ):
        raise ValueError("mutation workflow must distinguish baseline and replay runs in run-name")
    perms = parsed.get("permissions")
    select_perms = jobs["select"].get("permissions")
    if (
        not isinstance(perms, dict)
        or perms.get("contents") != "read"
        or not isinstance(select_perms, dict)
        or select_perms.get("actions") != "read"
        or select_perms.get("contents") != "read"
    ):
        raise ValueError("mutation workflow is missing read-only actions/contents permissions")
    if "select-mutations.py" not in _YAML.job_run_text(jobs["select"]):
        raise ValueError("mutation workflow is missing select-mutations.py")
    for name, flag in (("mutation", "run_linux"), ("mutation-windows", "run_windows")):
        if _YAML.job_condition(jobs[name]) != f"needs.select.outputs.{flag} == 'true'":
            raise ValueError(f"mutation selection condition changed for {name}")
        if _YAML.job_needs(jobs[name]) != {"select"}:
            raise ValueError(f"{name} must depend on mutation selection")
    if _YAML.job_condition(jobs["mutation-results"]) != "always()" or _YAML.job_needs(
        jobs["mutation-results"]
    ) != {
        "select",
        "mutation",
        "mutation-windows",
    }:
        raise ValueError("mutation results must report every selected job")
    for job_name, job in jobs.items():
        if "continue-on-error" in job or any(
            "continue-on-error" in step for step in _YAML.job_steps(job, "mutation.yml", job_name)
        ):
            raise ValueError("mutation workflow must propagate failures")

    results_steps = _YAML.job_steps(jobs["mutation-results"], "mutation.yml", "mutation-results")
    if not any(
        isinstance(step.get("with"), dict) and step["with"].get("pattern") == "mutation-result-*"
        for step in results_steps
    ):
        raise ValueError("mutation results must consume shard reports: pattern: mutation-result-*")
    results_run = _YAML.job_run_text(jobs["mutation-results"])
    for required in ("report-mutations.py", "mutation-inputs/mutation-plan.json"):
        if required not in results_run:
            raise ValueError(f"mutation results must consume shard reports: {required}")

    mutation = jobs["mutation"]
    strategy = mutation.get("strategy")
    if not isinstance(strategy, dict):
        raise ValueError("Linux mutation job must define a matrix strategy")
    if strategy.get("matrix") != "${{ fromJSON(needs.select.outputs.linux_matrix) }}":
        raise ValueError(
            "Linux mutation coverage missing matrix: "
            "${{ fromJSON(needs.select.outputs.linux_matrix) }}"
        )
    if strategy.get("fail-fast") != "false":
        raise ValueError("Linux mutation coverage missing fail-fast: false")
    parallel = strategy.get("max-parallel")
    if not isinstance(parallel, str) or not parallel.isdigit() or not 1 <= int(parallel) <= 14:
        raise ValueError("Linux mutation concurrency must leave runner capacity for ordinary CI")

    mutation_steps = _YAML.job_steps(mutation, "mutation.yml", "mutation")
    mutation_run = _YAML.job_run_text(mutation)
    if not any(
        isinstance(step.get("with"), dict) and step["with"].get("name") == "mutation-inputs"
        for step in mutation_steps
    ):
        raise ValueError("Linux mutation coverage missing name: mutation-inputs")
    if not any(
        isinstance(step.get("with"), dict) and "cargo-nextest@" in str(step["with"].get("tool", ""))
        for step in mutation_steps
    ):
        raise ValueError("Linux mutation coverage missing cargo-nextest@")
    for required in (
        "run-mutations.py",
        'run "$MUTATION_SUITE" --partition "$MUTATION_PARTITION" --test-tool nextest',
    ):
        if required not in mutation_run:
            raise ValueError(f"Linux mutation coverage missing {required}")

    select_run = _YAML.job_run_text(jobs["select"])
    select_steps = _YAML.job_steps(jobs["select"], "mutation.yml", "select")
    select_paths = "\n".join(
        str(step["with"].get("path", ""))
        for step in select_steps
        if isinstance(step.get("with"), dict)
    )
    if "run-mutations.py plan" not in select_run:
        raise ValueError("mutation selection missing run-mutations.py plan")
    for required in ("cli/mutation-plan.json", "cli/mutants.diff"):
        if required not in select_paths:
            raise ValueError(f"mutation selection missing {required}")

    native = jobs["mutation-windows"]
    if native.get("runs-on") != "windows-latest":
        raise ValueError("native Windows mutation coverage missing runs-on: windows-latest")
    native_strategy = native.get("strategy")
    native_matrix = native_strategy.get("matrix") if isinstance(native_strategy, dict) else None
    if not isinstance(native_matrix, dict) or native_matrix.get("shard") != ["0", "1"]:
        raise ValueError("native Windows mutation coverage missing shard: [0, 1]")
    native_steps = _YAML.job_steps(native, "mutation.yml", "mutation-windows")
    if not any(
        isinstance(step.get("with"), dict) and "cargo-nextest@" in str(step["with"].get("tool", ""))
        for step in native_steps
    ):
        raise ValueError("native Windows mutation coverage missing cargo-nextest@")
    native_run = _YAML.job_run_text(native)
    for required in (
        "run-mutations.py",
        'run windows --partition "$env:MUTATION_SHARD/2" --test-tool nextest',
    ):
        if required not in native_run:
            raise ValueError(f"native Windows mutation coverage missing {required}")


def _expand_path_pattern(expr: str) -> set[str]:
    unescaped = expr.replace(r"\.", ".")

    def parse(pos: int, nested: bool = False) -> tuple[list[str], int]:
        alts: list[str] = []
        cur = [""]
        while pos < len(unescaped):
            ch = unescaped[pos]
            if ch == "(":
                sub, pos = parse(pos + 1, nested=True)
                cur = [prefix + part for prefix in cur for part in sub]
            elif ch == "|":
                alts.extend(cur)
                cur = [""]
                pos += 1
            elif ch == ")":
                if not nested:
                    raise ValueError(f"unbalanced FOCUSED file prefix: {expr}")
                alts.extend(cur)
                return alts, pos + 1
            else:
                cur = [prefix + ch for prefix in cur]
                pos += 1
        if nested:
            raise ValueError(f"unclosed FOCUSED file prefix: {expr}")
        alts.extend(cur)
        return alts, pos

    paths, end = parse(0)
    if (
        end != len(unescaped)
        or not paths
        or any(re.search(r"[\\*+?\[\]{}^$]", path) for path in paths)
    ):
        raise ValueError(f"unrecognized FOCUSED file prefix: {expr}")
    return set(paths)


def _split_top_level_alts(expr: str) -> list[str]:
    parts: list[str] = []
    buf: list[str] = []
    depth = 0
    index = 0
    while index < len(expr):
        ch = expr[index]
        if ch == "\\" and index + 1 < len(expr):
            buf.append(ch)
            buf.append(expr[index + 1])
            index += 2
            continue
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
            if depth < 0:
                raise ValueError(f"unbalanced FOCUSED symbol group: {expr}")
        elif ch == "|" and depth == 0:
            parts.append("".join(buf))
            buf = []
            index += 1
            continue
        buf.append(ch)
        index += 1
    if depth != 0:
        raise ValueError(f"unclosed FOCUSED symbol group: {expr}")
    parts.append("".join(buf))
    return parts


def check_mutation_symbols(cli_root: Path = CLI_ROOT, mutation_run: dict | None = None) -> None:
    """Verify every Rust file and symbol referenced in run-mutations.py exists in cli/src/."""
    if mutation_run is None:
        mutation_run = runpy.run_path(str(RUN_MUTATIONS))

    def read_source(rel_path: str) -> str:
        if not rel_path.startswith("src/"):
            raise ValueError(f"mutation path must stay under src/: {rel_path}")
        target = cli_root / rel_path
        if not target.is_file():
            raise ValueError(f"mutation reference points to missing file: {rel_path}")
        return target.read_text(encoding="utf-8")

    def require_fn(rel_path: str, source: str, symbol: str) -> None:
        if not re.search(rf"\bfn\s+{re.escape(symbol)}\b", source):
            raise ValueError(f"mutation reference {rel_path} is missing fn {symbol}")

    native_modules = mutation_run["NATIVE_MODULES"]
    for rel_path in native_modules:
        read_source(rel_path)

    windows_sources = {
        rel_path: read_source(rel_path) for rel_path in mutation_run["WINDOWS_FILES"]
    }

    for table_name in ("LINUX_EXCLUSIONS", "WINDOWS_EXCLUSIONS"):
        for option, value in mutation_run[table_name]:
            if option == "--exclude":
                read_source(value)
            elif option == "--exclude-re":
                match = re.match(r"^\^(src/[^:]+?):(.*)$", value)
                if match is None:
                    raise ValueError(f"unrecognized {table_name} file prefix: {value}")
                rel_path = match.group(1).replace(r"\.", ".")
                remainder = match.group(2)
                source = read_source(rel_path)
                if group := re.fullmatch(r"\.\*\\b\(([^)]+)\)\\b", remainder):
                    for symbol in group.group(1).split("|"):
                        require_fn(rel_path, source, symbol)
                elif single := re.fullmatch(r"\.\*\\b([A-Za-z_][A-Za-z0-9_]*)\\b", remainder):
                    require_fn(rel_path, source, single.group(1))
                elif module := re.fullmatch(r"\.\*\\b([A-Za-z_][A-Za-z0-9_]*)::", remainder):
                    if not re.search(rf"\bmod\s+{re.escape(module.group(1))}\b", source):
                        raise ValueError(
                            f"mutation reference {rel_path} is missing mod {module.group(1)}"
                        )
                elif impl := re.search(
                    r"(?:\bin|replace) <impl ([A-Za-z0-9_:]+) for "
                    r"([A-Za-z0-9_]+)(?:<[^>]*>)?>::([A-Za-z_][A-Za-z0-9_]*)(?: with \\\(\\\))?\$$",
                    remainder,
                ):
                    trait, target_type, method = impl.groups()
                    if not re.search(
                        rf"\bimpl\b[^{{;]*\b{re.escape(trait)}\b\s+for\s+{re.escape(target_type)}\b",
                        source,
                    ):
                        raise ValueError(
                            f"mutation reference {rel_path} is missing impl {trait} "
                            f"for {target_type}"
                        )
                    require_fn(rel_path, source, method)
                elif target_fn := re.search(
                    r"\bin (?:([A-Za-z_][A-Za-z0-9_]*)::)?([A-Za-z_][A-Za-z0-9_]*)\$$",
                    remainder,
                ):
                    type_name, fn_name = target_fn.groups()
                    if type_name is not None and not re.search(
                        rf"\bimpl\b[^{{;]*\b{re.escape(type_name)}\b", source
                    ):
                        raise ValueError(
                            f"mutation reference {rel_path} is missing impl {type_name}"
                        )
                    require_fn(rel_path, source, fn_name)
                elif remainder == r"[0-9]+:[0-9]+: replace \| with \^$":
                    if not re.search(r"\bconst\b[^;]*\|", source):
                        raise ValueError(
                            f"mutation reference {rel_path} has no bitwise-OR const "
                            "for | -> ^ exclusion"
                        )
                else:
                    raise ValueError(f"unrecognized {table_name} symbol pattern: {value}")
            else:
                raise ValueError(f"unexpected {table_name} option: {option}")

    native_suffix = "|^(?:" + "|".join(re.escape(path) for path in native_modules) + "):"
    windows_pattern = mutation_run["WINDOWS_PATTERN"]
    if not windows_pattern.endswith(native_suffix):
        raise ValueError("WINDOWS_PATTERN must include all NATIVE_MODULES")
    symbol_group = windows_pattern[: -len(native_suffix)]
    if not (symbol_group.startswith("(") and symbol_group.endswith(")")):
        raise ValueError(f"unrecognized WINDOWS_PATTERN symbol list: {symbol_group}")
    for symbol in symbol_group[1:-1].split("|"):
        if "::" in symbol:
            module, fn_name = symbol.split("::", 1)
            found = any(
                re.search(rf"\bmod\s+{re.escape(module)}\b", src)
                and re.search(rf"\bfn\s+{re.escape(fn_name)}\b", src)
                for src in windows_sources.values()
            )
        else:
            found = any(
                re.search(rf"\bfn\s+{re.escape(symbol)}\b", src) for src in windows_sources.values()
            )
        if not found:
            raise ValueError(f"WINDOWS_PATTERN symbol not found in WINDOWS_FILES: {symbol}")

    for suite, (files, pattern, _test) in mutation_run["FOCUSED"].items():
        if not files:
            raise ValueError(f"FOCUSED suite {suite!r} has no files")
        focused_sources = {rel_path: read_source(rel_path) for rel_path in files}
        match = re.match(r"^\^(src/[^:]+):\[0-9\]\+:\[0-9\]\+: (.+)\$$", pattern)
        if match is None:
            raise ValueError(f"unrecognized FOCUSED pattern for {suite!r}: {pattern}")
        pattern_files = _expand_path_pattern(match.group(1))
        missing_files = pattern_files - focused_sources.keys()
        if missing_files:
            raise ValueError(
                f"FOCUSED suite {suite!r} omits files matched by its regex: {sorted(missing_files)}"
            )
        body = match.group(2)
        if body.startswith("replace (") and body.endswith(")"):
            clauses = _split_top_level_alts(body[len("replace (") : -1])
        elif body.startswith("(") and body.endswith(")"):
            clauses = _split_top_level_alts(body[1:-1])
        else:
            clauses = [body]
        for clause in clauses:
            in_fn = re.search(
                r"\bin (?:([A-Za-z_][A-Za-z0-9_]*)::)?([A-Za-z_][A-Za-z0-9_]*)$",
                clause,
            )
            replace_fn = re.match(
                r"^(?:replace )?(?:([A-Za-z_][A-Za-z0-9_]*)::)?([A-Za-z_][A-Za-z0-9_]*)"
                r"(?: -> | with )",
                clause,
            )
            symbol_match = in_fn or replace_fn
            if symbol_match is None:
                raise ValueError(f"unrecognized FOCUSED symbol clause for {suite!r}: {clause}")
            type_name, fn_name = symbol_match.groups()
            found = any(
                re.search(rf"\bfn\s+{re.escape(fn_name)}\b", src)
                and (
                    type_name is None
                    or re.search(rf"\bimpl\b[^{{;]*\b{re.escape(type_name)}\b", src)
                )
                for src in focused_sources.values()
            )
            if not found:
                qualified = f"{type_name}::{fn_name}" if type_name else fn_name
                raise ValueError(
                    f"FOCUSED suite {suite!r} symbol not found in its files: {qualified}"
                )
