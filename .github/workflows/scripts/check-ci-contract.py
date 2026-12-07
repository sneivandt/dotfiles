#!/usr/bin/env python3
"""Check CI scheduling and reject accidental skips in the aggregate gate."""

import importlib.util
import json
import os
from pathlib import Path
import re
import sys


def _load_sibling(name: str):
    if name in sys.modules:
        return sys.modules[name]
    path = Path(__file__).resolve().with_name(f"{name}.py")
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load sibling module {name} from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


_META = _load_sibling("ci_metadata")
_YAML = _load_sibling("workflow_yaml")

WORKFLOW = Path(__file__).resolve().parents[1] / "ci.yml"
CLI_ROOT = Path(__file__).resolve().parents[3] / "cli"
RUN_MUTATIONS = Path(__file__).resolve().with_name("run-mutations.py")
INFORMATIONAL_JOBS = set(_META.INFORMATIONAL_JOBS)
JOB_CONDITIONS = _META.JOB_CONDITIONS
SPECIAL_CONDITIONS = _META.SPECIAL_CONDITIONS
ARTIFACT_DEPENDENCIES = _META.ARTIFACT_DEPENDENCIES
MATRIX_JOBS = _META.MATRIX_JOBS

parse_workflow = _YAML.parse_workflow
normalize_needs = _YAML.normalize_needs
job_blocks = _YAML.job_blocks
job_condition = _YAML.job_condition
job_needs = _YAML.job_needs
check_checkout_steps = _YAML.check_checkout_steps
_job_steps = _YAML.job_steps
_job_run_text = _YAML.job_run_text


def gate_dependencies(block: str | dict[str, object]) -> set[str]:
    needs = _YAML.as_job(block).get("needs")
    if not isinstance(needs, list) or not needs:
        raise ValueError("ci-success must have a needs list")
    return {str(name) for name in needs}


def check(workflow: str) -> None:
    check_checkout_steps(workflow, "ci.yml")
    arch_digests = set(re.findall(r"\barchlinux@sha256:[0-9a-f]{64}\b", workflow))
    if len(arch_digests) != 1:
        raise ValueError(
            f"ci.yml must pin a single archlinux@sha256 digest across jobs, found: {sorted(arch_digests)}"
        )
    parsed = parse_workflow(workflow, "ci.yml")
    jobs = parsed["jobs"]
    assert isinstance(jobs, dict)
    gate = jobs.get("ci-success")
    if not isinstance(gate, dict):
        raise ValueError("missing ci-success job")
    if job_condition(gate) != "always()":
        raise ValueError("ci-success must run under if: always()")
    for job in INFORMATIONAL_JOBS:
        if job not in jobs or jobs[job].get("continue-on-error") != "true":
            raise ValueError(f"informational job {job} is missing or no longer non-gating")
    required = jobs.keys() - INFORMATIONAL_JOBS - {"ci-success"}
    actual = gate_dependencies(gate)
    missing = required - actual
    extra = actual - required
    if missing or extra:
        raise ValueError(
            f"ci-success needs mismatch: missing={sorted(missing)}, unexpected={sorted(extra)}"
        )
    expected_conditions = {
        name: f"needs.classify-changes.outputs.{output} == 'true'"
        for name, output in JOB_CONDITIONS.items()
    } | SPECIAL_CONDITIONS
    condition_jobs = jobs.keys() - {"classify-changes", "ci-success"}
    if condition_jobs != expected_conditions.keys():
        raise ValueError(
            "CI condition contract mismatch: "
            f"missing={sorted(condition_jobs - expected_conditions.keys())}, "
            f"unexpected={sorted(expected_conditions.keys() - condition_jobs)}"
        )
    classify_job = jobs["classify-changes"]
    classify_outputs = classify_job.get("outputs") or {}
    for name, expected in expected_conditions.items():
        actual_condition = job_condition(jobs[name])
        if actual_condition != expected:
            raise ValueError(
                f"{name} condition changed: expected {expected!r}, got {actual_condition!r}"
            )
        if "classify-changes" not in job_needs(jobs[name]):
            raise ValueError(f"{name} must depend on classify-changes")
        output = JOB_CONDITIONS[name]
        if classify_outputs.get(output) != f"${{{{ steps.classify.outputs.{output} }}}}":
            raise ValueError(f"classify-changes must expose {output}")

    for name, platform in ARTIFACT_DEPENDENCIES.items():
        if f"build-{platform}" not in job_needs(jobs[name]):
            raise ValueError(f"{name} must depend on its {platform} artifact")
    for name, output in MATRIX_JOBS.items():
        strategy = jobs[name].get("strategy")
        matrix = strategy.get("matrix") if isinstance(strategy, dict) else None
        if matrix != f"${{{{ fromJSON(needs.classify-changes.outputs.{output}) }}}}":
            raise ValueError(f"{name} must use the classified matrix")
    gate_steps = _job_steps(gate, "ci.yml", "ci-success")
    if not any(
        "check-ci-contract.py --results" in str(step.get("run", ""))
        and isinstance(step.get("env"), dict)
        and step["env"].get("CI_NEEDS") == "${{ toJSON(needs) }}"
        for step in gate_steps
    ):
        raise ValueError("ci-success must verify selected jobs, not just absence of failures")

    for job, command in {
        "docs-links": "check_docs.py links",
        "docs-contracts": "check_docs.py contracts",
    }.items():
        if command not in _job_run_text(jobs[job]):
            raise ValueError(f"{job} must execute its documentation checks")
    classify_perms = classify_job.get("permissions") or {}
    if not isinstance(classify_perms, dict) or classify_perms.get("deployments") != "read":
        raise ValueError("documentation selection is missing deployments: read")
    classify_steps = _job_steps(classify_job, "ci.yml", "classify-changes")
    if not any("docs-publication-base.py" in str(step.get("run", "")) for step in classify_steps):
        raise ValueError("documentation selection is missing docs-publication-base.py")
    if not any(
        isinstance(step.get("env"), dict)
        and step["env"].get("DOCS_BASE_SHA") == "${{ steps.published-docs.outputs.base_sha }}"
        for step in classify_steps
    ):
        raise ValueError(
            "documentation selection is missing DOCS_BASE_SHA: ${{ steps.published-docs.outputs.base_sha }}"
        )
    if not any(
        "hooks/check-sensitive.sh --range" in str(step.get("run", ""))
        and isinstance(step.get("env"), dict)
        and step["env"].get("BASE_SHA") == "${{ steps.range.outputs.base_sha }}"
        and step["env"].get("HEAD_SHA") == "${{ steps.range.outputs.head_sha }}"
        for step in classify_steps
    ):
        raise ValueError(
            "classify-changes must scan the commit range with hooks/check-sensitive.sh --range"
        )


def check_mutation(workflow: str) -> None:
    _load_sibling("ci_contract_mutations").check_mutation(workflow)


def check_release(workflow: str) -> None:
    check_checkout_steps(workflow, "release.yml")
    parsed = parse_workflow(workflow, "release.yml")
    concurrency = parsed.get("concurrency")
    if not isinstance(concurrency, dict) or concurrency.get("group") != "release":
        raise ValueError("release workflow is missing serialized release concurrency")
    if concurrency.get("cancel-in-progress") != "false":
        raise ValueError("release workflow is missing non-cancelling release concurrency")
    triggers = parsed.get("on")
    if isinstance(triggers, dict) and "workflow_dispatch" in triggers:
        raise ValueError("release workflow permits cache-poisonable manual dispatches")
    if "github.event.workflow_run.head_sha || github.sha" in workflow:
        raise ValueError("releases can fall back to an unverified workflow commit")

    jobs = parsed["jobs"]
    assert isinstance(jobs, dict)
    if job_condition(jobs["version"]) != "needs.check-ci.outputs.run_release == 'true'":
        raise ValueError("release version resolution must require changed binary inputs")
    version_outputs = jobs["version"].get("outputs") or {}
    version_steps = _job_steps(jobs["version"], "release.yml", "version")
    if "needs.check-ci.outputs.sha" not in str(version_outputs) and not any(
        "needs.check-ci.outputs.sha" in str(step) for step in version_steps
    ):
        raise ValueError("release version resolution is missing the validated CI commit handoff")

    classify_job = jobs["check-ci"]
    classify_condition = job_condition(classify_job) or ""
    for guard in (
        "github.event.workflow_run.conclusion == 'success'",
        "github.event.workflow_run.event == 'push'",
        "github.event.workflow_run.head_branch == 'main'",
        "github.event.workflow_run.head_repository.full_name == github.repository",
    ):
        if guard not in classify_condition:
            raise ValueError(f"release classification is missing {guard}")
    classify_outputs = classify_job.get("outputs") or {}
    if classify_outputs.get("run_release") != "${{ steps.classify.outputs.run_release }}":
        raise ValueError(
            "release classification is missing run_release: ${{ steps.classify.outputs.run_release }}"
        )
    classify_steps = _job_steps(classify_job, "release.yml", "check-ci")
    if not any(
        isinstance(step.get("with"), dict)
        and step["with"].get("ref") == "${{ steps.resolve.outputs.sha }}"
        for step in classify_steps
    ):
        raise ValueError("release classification is missing ref: ${{ steps.resolve.outputs.sha }}")
    if "classify-release.sh" not in _job_run_text(classify_job):
        raise ValueError("release classification is missing classify-release.sh")

    for name in ("build-linux", "build-windows", "release"):
        if "version" not in job_needs(jobs[name]):
            raise ValueError(f"release {name} must depend on the selected version")
    for name in ("build-linux", "build-windows"):
        build_steps = _job_steps(jobs[name], "release.yml", name)
        if not any(
            isinstance(step.get("with"), dict) and step["with"].get("retention-days") == "1"
            for step in build_steps
        ):
            raise ValueError(f"release {name} handoff artifact is not limited to one-day retention")
    for name, command in {
        "version": 'release-tag.sh next "$date_part"',
        "release": 'release-tag.sh check "$VERSION"',
    }.items():
        if command not in _job_run_text(jobs[name]):
            raise ValueError(f"release {name} must use the checked remote tag helper")

    release_job = jobs["release"]
    release_perms = release_job.get("permissions") or {}
    for perm, description in (
        ("id-token", "OIDC permission for provenance signing"),
        ("attestations", "attestation upload permission"),
    ):
        if not isinstance(release_perms, dict) or release_perms.get(perm) != "write":
            raise ValueError(f"release workflow is missing {description}")

    release_steps = _job_steps(release_job, "release.yml", "release")
    step_positions = {
        step.get("name"): idx
        for idx, step in enumerate(release_steps)
        if isinstance(step.get("name"), str)
    }
    attest_idx = step_positions.get("Attest build provenance")
    verify_idx = step_positions.get("Verify attestation discoverability")
    create_idx = step_positions.get("Create release")
    if (
        attest_idx is None
        or verify_idx is None
        or create_idx is None
        or not (attest_idx < verify_idx < create_idx)
    ):
        raise ValueError("release provenance is not verified before publication")

    attest_step = release_steps[attest_idx]
    verify_step = release_steps[verify_idx]
    create_step = release_steps[create_idx]
    if not str(attest_step.get("uses", "")).startswith("actions/attest-build-provenance@"):
        raise ValueError("release workflow is missing the build provenance action")
    attest_with = attest_step.get("with")
    subjects = {
        line.strip()
        for line in str(
            attest_with.get("subject-path", "") if isinstance(attest_with, dict) else ""
        ).splitlines()
        if line.strip()
    }
    for subject, description in (
        ("dotfiles-linux-x86_64", "the Linux x86_64 attestation subject"),
        ("dotfiles-linux-aarch64", "the Linux aarch64 attestation subject"),
        ("dotfiles-windows-x86_64.exe", "the Windows attestation subject"),
    ):
        if subject not in subjects:
            raise ValueError(f"release workflow is missing {description}")
    if 'gh attestation verify "$artifact" --repo "$GITHUB_REPOSITORY"' not in str(
        verify_step.get("run", "")
    ):
        raise ValueError("release workflow is missing the attestation discoverability check")
    create_with = create_step.get("with")
    if (
        not isinstance(create_with, dict)
        or create_with.get("target_commitish") != "${{ needs.version.outputs.sha }}"
    ):
        raise ValueError("release workflow is missing the exact tested release tag target")


def check_pages(workflow: str, ci_workflow: str) -> None:
    _load_sibling("ci_contract_pages").check_pages(workflow, ci_workflow)


def check_mutation_symbols(cli_root: Path = CLI_ROOT, mutation_run: dict | None = None) -> None:
    _load_sibling("ci_contract_mutations").check_mutation_symbols(cli_root, mutation_run)


def check_results(needs: dict) -> None:
    expected_jobs = JOB_CONDITIONS.keys() - INFORMATIONAL_JOBS
    if needs.keys() != expected_jobs | {"classify-changes"}:
        raise ValueError("CI results do not contain exactly the gating jobs")
    classification = needs["classify-changes"]
    if classification["result"] != "success":
        raise ValueError("change classification did not succeed")
    outputs = classification["outputs"]
    for name in sorted(expected_jobs):
        output = JOB_CONDITIONS[name]
        selected = outputs.get(output)
        if selected not in {"true", "false"}:
            raise ValueError(f"missing or invalid classification output: {output}")
        expected = "success" if selected == "true" else "skipped"
        actual = needs[name]["result"]
        if actual != expected:
            raise ValueError(f"{name}: expected {expected}, got {actual}")


if __name__ == "__main__":
    try:
        if len(sys.argv) == 3 and sys.argv[1] == "--release":
            source = (
                sys.stdin.read()
                if sys.argv[2] == "-"
                else Path(sys.argv[2]).read_text(encoding="utf-8")
            )
            check_release(source)
            print("Release workflow matches the contract")
            sys.exit(0)
        for workflow_path in sorted(WORKFLOW.parent.glob("*.yml")):
            check_checkout_steps(workflow_path.read_text(encoding="utf-8"), workflow_path.name)
        check(WORKFLOW.read_text(encoding="utf-8"))
        check_mutation(WORKFLOW.with_name("mutation.yml").read_text(encoding="utf-8"))
        check_mutation_symbols()
        check_release(WORKFLOW.with_name("release.yml").read_text(encoding="utf-8"))
        check_pages(
            WORKFLOW.with_name("pages.yml").read_text(encoding="utf-8"),
            WORKFLOW.read_text(encoding="utf-8"),
        )
        if sys.argv[1:] == ["--results"]:
            check_results(json.loads(os.environ["CI_NEEDS"]))
        elif sys.argv[1:]:
            raise ValueError(f"unsupported arguments: {' '.join(sys.argv[1:])}")
    except ValueError as error:
        print(f"CI contract failed: {error}", file=sys.stderr)
        sys.exit(1)
    print("CI job gate and scheduling conditions match the contract")
