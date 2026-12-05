#!/bin/sh
#
# Runs fast targeted local checks for files that have caused recent CI failures.
# This complements check-rust.sh, which owns Rust fmt/clippy/test checks.
#
# Full-mode checks run only when DOTFILES_HOOKS_FULL=1 so ordinary commits stay
# fast.
#
# Can be run standalone or called from the pre-commit hook.
# Usage: sh check-ci-guards.sh

set -o errexit
set -o nounset

RED=$(printf '\033[0;31m')
YELLOW=$(printf '\033[1;33m')
DIM=$(printf '\033[2m')
NC=$(printf '\033[0m')

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
# shellcheck source=hooks/staged-tree.sh
. "$SCRIPT_DIR/staged-tree.sh"

init_staged_tree_context

resolve_repo_file() {
  rel_path="$1"
  if [ -n "$CHECK_ROOT" ] && [ -f "$CHECK_ROOT/$rel_path" ]; then
    printf '%s\n' "$CHECK_ROOT/$rel_path"
  elif [ -f "$WORKTREE_ROOT/$rel_path" ]; then
    printf '%s\n' "$WORKTREE_ROOT/$rel_path"
  elif [ -f "$SCRIPT_DIR/../$rel_path" ]; then
    printf '%s\n' "$SCRIPT_DIR/../$rel_path"
  else
    return 1
  fi
}

run_cargo() {
  (
    cd "$REPO_ROOT/cli" &&
      CARGO_TARGET_DIR="$HOOK_CARGO_TARGET_DIR" \
      DOTFILES_VERSION="${DOTFILES_VERSION:-dev-hook}" \
      cargo "$@"
  )
}

has_staged_match() {
  # Used only to detect staged changes to metadata/lint scripts before
  # exporting the staged tree.
  changed=$(git -C "$WORKTREE_ROOT" diff --cached --name-only --no-renames "$against" -- "$@") || exit 1
  [ -n "$changed" ]
}

CI_METADATA=""
STAGED_CATEGORIES=""

require_ci_metadata() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping CI guards: python3 not installed.%s\n' "$DIM" "$NC"
    exit 0
  fi
  if ! CI_METADATA=$(resolve_repo_file ".github/workflows/scripts/ci_metadata.py"); then
    printf '%sSkipping CI guards: ci_metadata.py not found.%s\n' "$DIM" "$NC"
    exit 0
  fi
}

classify_staged_categories() {
  tmp_list=$(mktemp)
  if ! git -C "$WORKTREE_ROOT" diff --cached --name-only --no-renames -z "$against" -- > "$tmp_list"; then
    rm -f "$tmp_list"
    exit 1
  fi
  STAGED_CATEGORIES=$(python3 -B "$CI_METADATA" classify-staged < "$tmp_list") || {
    status=$?
    rm -f "$tmp_list"
    exit "$status"
  }
  rm -f "$tmp_list"
}

has_staged_token() {
  case "
$STAGED_CATEGORIES
" in
    *"
$1
"*) return 0 ;;
    *) return 1 ;;
  esac
}

has_staged_linter() {
  has_staged_token "linter:$1"
}

has_staged_guard() {
  has_staged_token "guard:$1"
}

staged_linter_inputs() {
  category="$1"
  output="$2"
  all_staged="$CHECK_STAGE_DIR/.all-staged"
  if [ ! -f "$all_staged" ]; then
    git -C "$WORKTREE_ROOT" diff --cached --name-only --no-renames --diff-filter=d -z "$against" -- > "$all_staged"
  fi
  python3 -B "$CI_METADATA" filter-linter "$category" < "$all_staged" > "$output"
}

abort_with_hint() {
  message="$1"
  hint="$2"
  printf '\n%s======================================================%s\n' "$RED" "$NC"
  printf '%sCommit aborted: %s%s\n' "$RED" "$message" "$NC"
  printf '%sRun:%s\n' "$YELLOW" "$NC"
  printf "  %s\n" "$hint"
  printf '%sor bypass with:%s\n' "$YELLOW" "$NC"
  printf "  git commit --no-verify\n\n"
  exit 1
}

run_staged_linter() {
  category="$1"
  abort_message="$2"
  abort_hint="$3"

  prepare_staged_tree
  inputs="$CHECK_STAGE_DIR/.${category}-inputs"
  staged_linter_inputs "$category" "$inputs"
  if [ ! -s "$inputs" ]; then
    return 0
  fi
  runner=$(resolve_repo_file ".github/workflows/scripts/check_lint.py") || {
    printf '%sSkipping %s linter: check_lint.py not found.%s\n' "$DIM" "$category" "$NC"
    return 0
  }
  if ! python3 -B "$runner" \
    --root "$CHECK_ROOT" \
    --config-root "$WORKTREE_ROOT" \
    --files-from0 "$inputs" \
    --skip-missing \
    "$category"; then
    abort_with_hint "$abort_message" "$abort_hint"
  fi
}

run_config_validation() {
  if ! command -v cargo >/dev/null 2>&1; then
    printf '%sSkipping typed config validation: cargo not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  if [ -f "$REPO_ROOT/cli/rust-toolchain.toml" ]; then
    toolchain_check=$(resolve_repo_file "hooks/check-toolchain.sh")
    sh "$toolchain_check" "$REPO_ROOT/cli"
  fi
  printf "Running typed config validation...\n"
  if ! run_cargo run --locked --quiet --profile ci --manifest-path "$MANIFEST" -- \
    check --root "$REPO_ROOT" -p desktop \
    --only config-diagnostics,symlink-sources,config-files 2>&1; then
    abort_with_hint \
      "configuration validation failed." \
      "cd cli && cargo run --locked --profile ci -- check --root .. -p desktop --only config-diagnostics,symlink-sources,config-files"
  fi

  if full_checks_enabled; then
    printf "Running config drift integration test...\n"
    if ! run_cargo test --locked --profile ci --manifest-path "$MANIFEST" --test config_drift 2>&1; then
      abort_with_hint \
        "config drift tests failed." \
        "cd cli && cargo test --locked --profile ci --test config_drift"
    fi
  else
    printf '%sSkipping config drift integration test: set DOTFILES_HOOKS_FULL=1 to run it.%s\n' "$DIM" "$NC"
  fi
}

run_dependency_guards() {
  prepare_staged_tree
  if grep -nE '=[[:space:]]*"\*"' "$MANIFEST"; then
    abort_with_hint \
      "Cargo.toml contains a wildcard dependency." \
      "replace wildcard dependency versions in cli/Cargo.toml"
  fi

  if full_checks_enabled && run_cargo deny --version >/dev/null 2>&1; then
    printf "Running cargo-deny bans/licenses/sources checks...\n"
    if ! run_cargo deny --manifest-path "$MANIFEST" check bans licenses sources 2>&1; then
      abort_with_hint \
        "cargo-deny reported dependency policy violations." \
        "cd cli && cargo deny check bans licenses sources"
    fi
  elif full_checks_enabled; then
    printf '%sSkipping cargo-deny: cargo-deny not installed.%s\n' "$DIM" "$NC"
    printf '%s  Install: cargo install cargo-deny --locked%s\n' "$DIM" "$NC"
  else
    printf '%sSkipping cargo-deny: set DOTFILES_HOOKS_FULL=1 to run it.%s\n' "$DIM" "$NC"
  fi
}

run_ci_contract_guards() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping CI contract guards: python3 not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  contract="$REPO_ROOT/.github/workflows/scripts/check-ci-contract.py"
  if [ ! -f "$REPO_ROOT/.github/workflows/ci.yml" ] || [ ! -f "$contract" ]; then
    return 0
  fi
  printf "Running CI contract guards...\n"
  if ! python3 -B "$contract" 2>&1; then
    abort_with_hint \
      "CI workflow contract check failed." \
      "python3 -B .github/workflows/scripts/check-ci-contract.py"
  fi
}

run_doc_links_guards() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping doc link guards: python3 not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  checker="$REPO_ROOT/.github/workflows/scripts/check-doc-links.py"
  if [ ! -f "$checker" ]; then
    return 0
  fi
  printf "Running documentation link checks...\n"
  if ! python3 -B "$checker" "$REPO_ROOT" 2>&1; then
    abort_with_hint \
      "documentation link check failed." \
      "python3 -B .github/workflows/scripts/check-doc-links.py ."
  fi
}

run_skills_guards() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping skill metadata guards: python3 not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  checker="$REPO_ROOT/.agents/skills/skill-maintenance/scripts/check-skills.py"
  if [ ! -f "$checker" ]; then
    return 0
  fi
  printf "Running agent skill metadata checks...\n"
  if ! python3 -B "$checker" "$REPO_ROOT" 2>&1; then
    abort_with_hint \
      "agent skill metadata check failed." \
      "python3 -B .agents/skills/skill-maintenance/scripts/check-skills.py ."
  fi
}

run_wrapper_parity_guards() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping wrapper parity guards: python3 not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  checker="$REPO_ROOT/tests/wrapper/test_parity.py"
  if [ ! -f "$checker" ]; then
    return 0
  fi
  printf "Running wrapper parity checks...\n"
  if ! python3 -B "$checker" 2>&1; then
    abort_with_hint \
      "wrapper parity check failed." \
      "python3 -B tests/wrapper/test_parity.py"
  fi
}

run_wrapper_guards() {
  prepare_staged_tree
  printf "Running Linux shell wrapper tests...\n"
  export DIR="$REPO_ROOT"
  if [ -z "${BINARY_PATH:-}" ]; then
    if [ -x "$WORKTREE_ROOT/cli/target/dev-opt/dotfiles" ]; then
      BINARY_PATH="$WORKTREE_ROOT/cli/target/dev-opt/dotfiles"
    elif [ -x "$WORKTREE_ROOT/cli/target/ci/dotfiles" ]; then
      BINARY_PATH="$WORKTREE_ROOT/cli/target/ci/dotfiles"
    else
      BINARY_PATH=""
    fi
  fi
  export BINARY_PATH
  if ! python3 -B "$REPO_ROOT/tests/wrapper/test_shell_wrapper_linux.py"; then
    abort_with_hint \
      "Linux shell wrapper tests failed." \
      "DIR=\"\$(git rev-parse --show-toplevel)\" BINARY_PATH=\"\" python3 -B tests/wrapper/test_shell_wrapper_linux.py"
  fi
}

run_release_workflow_guards() {
  if ! command -v python3 >/dev/null 2>&1; then
    printf '%sSkipping release workflow guards: python3 not installed.%s\n' "$DIM" "$NC"
    return
  fi

  prepare_staged_tree
  printf "Running release workflow guards...\n"

  if ! workflow_contents=$(git -C "$WORKTREE_ROOT" show ":.github/workflows/release.yml"); then
    abort_with_hint \
      "staged release workflow cannot be read." \
      "stage .github/workflows/release.yml before running the publishing guards"
  fi

  contract=$(resolve_repo_file ".github/workflows/scripts/check-ci-contract.py")
  if ! printf '%s\n' "$workflow_contents" | python3 -B "$contract" --release - 2>&1; then
    abort_with_hint \
      "release workflow contract check failed." \
      "python3 -B .github/workflows/scripts/check-ci-contract.py"
  fi
}

if has_staged_match .github/workflows/scripts/ci_metadata.py .github/workflows/scripts/check_lint.py; then
  prepare_staged_tree
fi

require_ci_metadata
classify_staged_categories

if has_staged_guard config; then
  run_config_validation
fi

if has_staged_guard dependency; then
  run_dependency_guards
fi

if has_staged_linter shell; then
  run_staged_linter shell \
    "ShellCheck reported issues." \
    "sh .github/workflows/scripts/shellcheck.sh <staged shell files>"
fi

if has_staged_linter zsh; then
  run_staged_linter zsh \
    "Zsh syntax check reported issues." \
    "zsh -n <staged zsh files>"
fi

if has_staged_linter powershell; then
  run_staged_linter powershell \
    "PSScriptAnalyzer reported issues." \
    "pwsh -NoProfile -File .github/workflows/scripts/psscriptanalyzer.ps1 <staged PowerShell files>"
fi

if has_staged_linter python; then
  run_staged_linter python \
    "Ruff reported Python lint issues." \
    "ruff check --config .github/linters/ruff.toml <staged python files>"
fi

if has_staged_linter lua; then
  run_staged_linter lua \
    "Luacheck reported Lua lint issues." \
    "luacheck --config .github/linters/luacheckrc <staged lua files>"
fi

if has_staged_linter qml; then
  run_staged_linter qml \
    "qmllint reported QML/JS lint issues." \
    "sh tests/desktop/quickshell/test-desktop-qml.sh --lint-only"
fi

if has_staged_linter structured; then
  run_staged_linter structured \
    "Structured file validation reported issues." \
    "python3 -B .github/workflows/scripts/check-structured-files.py --root ."
fi

if has_staged_guard wrapper-parity; then
  run_wrapper_parity_guards
fi

if has_staged_guard wrapper-linux; then
  if full_checks_enabled; then
    run_wrapper_guards
  else
    printf '%sSkipping Linux shell wrapper tests: set DOTFILES_HOOKS_FULL=1 to run them.%s\n' "$DIM" "$NC"
  fi
fi

if has_staged_linter workflows; then
  run_staged_linter workflows \
    "actionlint reported GitHub Actions workflow issues." \
    "python3 -B .github/workflows/scripts/check_lint.py workflows"
fi

if has_staged_guard release-workflow; then
  run_release_workflow_guards
fi

if has_staged_guard ci-contract; then
  run_ci_contract_guards
fi

if has_staged_guard doc-links; then
  run_doc_links_guards
fi

if has_staged_guard skills; then
  run_skills_guards
fi

exit 0
