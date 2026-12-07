"""GitHub Pages deployment workflow contract checks."""

from __future__ import annotations

import importlib.util
from pathlib import Path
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


def check_pages(workflow: str, ci_workflow: str) -> None:
    """Validate pages.yml build selection, artifact handoff, and ci.yml docs upload."""
    parsed = _YAML.parse_workflow(workflow, "pages.yml")
    jobs = parsed["jobs"]
    assert isinstance(jobs, dict)
    select, package, deploy = jobs["select-build"], jobs["package"], jobs["deploy"]
    select_condition = _YAML.job_condition(select) or ""
    for guard in (
        "github.event.workflow_run.conclusion == 'success'",
        "github.event.workflow_run.event == 'push'",
        "github.event.workflow_run.head_branch == 'main'",
        "github.event.workflow_run.head_repository.full_name == github.repository",
    ):
        if guard not in select_condition:
            raise ValueError(f"Pages build selection is missing {guard}")
    select_outputs = select.get("outputs") or {}
    if select_outputs.get("current") != "${{ steps.current.outputs.current }}":
        raise ValueError(
            "Pages build selection is missing current: ${{ steps.current.outputs.current }}"
        )
    select_steps = _YAML.job_steps(select, "pages.yml", "select-build")
    select_env: dict[str, object] = {}
    for step in select_steps:
        if isinstance(step.get("env"), dict):
            select_env.update(step["env"])
    for key, expected in (
        ("BUILD_SHA", "${{ github.event.workflow_run.head_sha }}"),
        ("CI_RUN_ID", "${{ github.event.workflow_run.id }}"),
    ):
        if select_env.get(key) != expected:
            raise ValueError(f"Pages build selection is missing {key}: {expected}")
    select_run = _YAML.job_run_text(select)
    for guard in (
        'if [ "$current_sha" = "$BUILD_SHA" ] && [ "$GITHUB_SHA" = "$BUILD_SHA" ]; then',
        'case "$site_result" in',
        'select(.name == "Docs: Content and site") | .conclusion',
        "skipped)",
        "success) ;;",
        '*) echo "Cannot verify the CI documentation site job: $site_result" >&2; exit 1 ;;',
    ):
        if guard not in select_run:
            raise ValueError(f"Pages build selection is missing {guard}")
    if "environment" in select:
        raise ValueError(
            "Pages build selection must run before entering the deployment environment"
        )

    if _YAML.job_needs(package) != {"select-build"}:
        raise ValueError("Pages packaging is missing needs: select-build")
    if _YAML.job_condition(package) != "needs.select-build.outputs.current == 'true'":
        raise ValueError(
            "Pages packaging is missing if: needs.select-build.outputs.current == 'true'"
        )
    package_env = package.get("env") or {}
    if (
        not isinstance(package_env, dict)
        or package_env.get("PAGES_ARTIFACT") != "github-pages-${{ github.run_attempt }}"
    ):
        raise ValueError(
            "Pages packaging is missing PAGES_ARTIFACT: github-pages-${{ github.run_attempt }}"
        )
    package_outputs = package.get("outputs") or {}
    if package_outputs.get("artifact_name") != "${{ env.PAGES_ARTIFACT }}":
        raise ValueError("Pages packaging is missing artifact_name: ${{ env.PAGES_ARTIFACT }}")
    package_steps = _YAML.job_steps(package, "pages.yml", "package")
    if not any(
        isinstance(step.get("with"), dict)
        and step["with"].get("run-id") == "${{ github.event.workflow_run.id }}"
        and step["with"].get("name") == "docs-site"
        for step in package_steps
    ):
        raise ValueError(
            "Pages packaging is missing docs-site artifact download from workflow_run.id"
        )
    if not any(
        str(step.get("uses", "")).startswith("actions/upload-pages-artifact@")
        and isinstance(step.get("with"), dict)
        and step["with"].get("name") == "${{ env.PAGES_ARTIFACT }}"
        for step in package_steps
    ):
        raise ValueError("Pages packaging is missing name: ${{ env.PAGES_ARTIFACT }}")

    if _YAML.job_needs(deploy) != {"package"}:
        raise ValueError("Pages deployment is missing needs: package")
    deploy_env = deploy.get("environment") or {}
    if (
        not isinstance(deploy_env, dict)
        or deploy_env.get("url") != "${{ steps.deployment.outputs.page_url }}"
    ):
        raise ValueError(
            "Pages deployment is missing url: ${{ steps.deployment.outputs.page_url }}"
        )
    deploy_steps = _YAML.job_steps(deploy, "pages.yml", "deploy")
    if not any(
        isinstance(step.get("with"), dict)
        and step["with"].get("artifact_name") == "${{ needs.package.outputs.artifact_name }}"
        for step in deploy_steps
    ):
        raise ValueError(
            "Pages deployment is missing artifact_name: ${{ needs.package.outputs.artifact_name }}"
        )
    if any(
        str(step.get("uses", "")).startswith("actions/upload-pages-artifact@")
        for step in deploy_steps
    ):
        raise ValueError("Retrying Pages deployment must not upload another artifact")
    if any(
        str(step.get("uses", "")).startswith("actions/checkout@")
        for step in package_steps + deploy_steps
    ):
        raise ValueError("Pages deployment must use the verified artifact, not execute a checkout")

    ci_doc = _YAML.parse_workflow(ci_workflow, "ci.yml")
    docs = ci_doc["jobs"]["docs"]
    docs_run = _YAML.job_run_text(docs)
    for required in (
        "check_docs.py site",
        "npx playwright install --with-deps --only-shell chromium",
    ):
        if required not in docs_run:
            raise ValueError(f"CI documentation artifact is missing {required}")
    docs_steps = _YAML.job_steps(docs, "ci.yml", "docs")
    if not any(
        step.get("if") == "github.event_name == 'push' && github.ref == 'refs/heads/main'"
        and isinstance(step.get("with"), dict)
        and step["with"].get("name") == "docs-site"
        and step["with"].get("path") == "docs/dist/"
        for step in docs_steps
    ):
        raise ValueError(
            "CI documentation artifact is missing main-push docs-site upload of docs/dist/"
        )
