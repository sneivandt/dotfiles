#!/bin/sh
set -eu

REPO_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
LINT_ONLY=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --lint-only)
      LINT_ONLY=1
      shift
      ;;
    --root)
      if [ "$#" -lt 2 ]; then
        echo "ERROR: --root requires a directory argument" >&2
        exit 2
      fi
      REPO_ROOT=$(CDPATH='' cd -- "$2" && pwd)
      shift 2
      ;;
    --)
      shift
      break
      ;;
    -*)
      echo "ERROR: unknown option: $1" >&2
      exit 2
      ;;
    *)
      break
      ;;
  esac
done

resolve_qmllint() {
  if [ -n "${QT_ROOT_DIR:-}" ] && [ -x "$QT_ROOT_DIR/bin/qmllint" ]; then
    printf '%s\n' "$QT_ROOT_DIR/bin/qmllint"
    return 0
  fi
  if [ -x /usr/lib/qt6/bin/qmllint ]; then
    printf '%s\n' /usr/lib/qt6/bin/qmllint
    return 0
  fi
  if command -v qmllint6 >/dev/null 2>&1; then
    command -v qmllint6
    return 0
  fi
  if command -v qmllint >/dev/null 2>&1; then
    candidate=$(command -v qmllint)
    # Reject Qt 5 qmllint (e.g. /usr/bin/qmllint on Arch when qt5-declarative is installed).
    if "$candidate" --help 2>&1 | grep -q -- --ignore-settings; then
      printf '%s\n' "$candidate"
      return 0
    fi
  fi
  return 1
}

resolve_qmltestrunner() {
  if [ -n "${QT_ROOT_DIR:-}" ] && [ -x "$QT_ROOT_DIR/bin/qmltestrunner" ]; then
    printf '%s\n' "$QT_ROOT_DIR/bin/qmltestrunner"
    return 0
  fi
  if [ -x /usr/lib/qt6/bin/qmltestrunner ]; then
    printf '%s\n' /usr/lib/qt6/bin/qmltestrunner
    return 0
  fi
  if command -v qmltestrunner6 >/dev/null 2>&1; then
    command -v qmltestrunner6
    return 0
  fi
  if command -v qmltestrunner >/dev/null 2>&1; then
    command -v qmltestrunner
    return 0
  fi
  return 1
}

linter=$(resolve_qmllint || true)

run_qmllint() {
  mode=$1
  shift
  if [ "$#" -eq 0 ]; then
    return 0
  fi
  if "$linter" --help 2>&1 | grep -q -- --only-explicit-categories; then
    if [ "$mode" = production ]; then
      set -- --read-only-property=error "$@"
    fi
    set -- \
      --only-explicit-categories \
      --syntax=error \
      --duplicate-property-binding=error \
      --duplicated-name=error \
      --duplicate-import=error \
      --alias-cycle=error \
      --inheritance-cycle=error \
      --invalid-lint-directive=error \
      --assignment-in-condition=error \
      --unintentional-empty-block=error \
      --unreachable-code=error \
      --var-used-before-declaration=error \
      --eval=error \
      --with=error \
      --deprecated=error \
      --non-list-property=error \
      --prefixed-import-type=error \
      --signal-handler-parameters=error \
      --unresolved-alias=error \
      --access-singleton-via-object=error \
      --top-level-component=error \
      --use-proper-function=error \
      --Quick.layout-positioning=error \
      --Quick.attached-property-type=error \
      --Quick.anchor-combinations=error \
      --Quick.controls-native-customize=error \
      --Quick.unexpected-var-type=error \
      --Quick.property-changes-parsed=error \
      "$@"
  else
    # Qt 6.8 fallback for older local installations (CI runs Qt 6.10+):
    # Qt 6.8 lacks --only-explicit-categories and `error` severity, using
    # `warning` as its failing level.
    if [ "$mode" = production ]; then
      set -- --read-only-property=warning "$@"
    else
      set -- --read-only-property=disable "$@"
    fi
    set -- \
      --ignore-settings \
      --required=disable \
      --unresolved-alias=disable \
      --import=disable \
      --deprecated=disable \
      --signal-handler-parameters=disable \
      --missing-type=disable \
      --unresolved-type=disable \
      --restricted-type=disable \
      --prefixed-import-type=disable \
      --incompatible-type=disable \
      --missing-property=disable \
      --non-list-property=disable \
      --unqualified=disable \
      --unused-imports=disable \
      --multiline-strings=disable \
      --use-proper-function=disable \
      --access-singleton-via-object=disable \
      --top-level-component=disable \
      --uncreatable-type=disable \
      --Quick.layout-positioning=disable \
      --Quick.attached-property-type=disable \
      --Quick.anchor-combinations=disable \
      --Quick.controls-native-customize=disable \
      --Quick.unexpected-var-type=disable \
      --Quick.property-changes-parsed=disable \
      --duplicate-property-binding=warning \
      --duplicated-name=warning \
      --alias-cycle=warning \
      --inheritance-cycle=warning \
      --invalid-lint-directive=warning \
      --var-used-before-declaration=warning \
      --with=warning \
      "$@"
  fi
  "$linter" \
    -I "$REPO_ROOT/tests/desktop/quickshell/qml/mocks" \
    -I "$REPO_ROOT/symlinks/config/quickshell" \
    "$@"
}

if [ -z "$linter" ]; then
  if [ "$LINT_ONLY" -eq 1 ]; then
    echo "ERROR: Qt 6 qmllint not found" >&2
    exit 1
  fi
  echo "ERROR: Qt 6 qmllint not found alongside qmltestrunner" >&2
  exit 1
fi

if [ -n "${QT_QMLLINT_INTERNAL_MODE:-}" ]; then
  run_qmllint "$QT_QMLLINT_INTERNAL_MODE" "$@"
  exit 0
fi

if [ "$#" -gt 0 ]; then
  # Separate explicit file arguments into production vs test inputs without
  # word-splitting filenames.
  prod_tmp=$(mktemp)
  test_tmp=$(mktemp)
  trap 'rm -f "$prod_tmp" "$test_tmp"' EXIT HUP INT TERM
  for raw_path do
    case "$raw_path" in
      /*) file_path="$raw_path" ;;
      ./*) file_path="$REPO_ROOT/${raw_path#./}" ;;
      *) file_path="$REPO_ROOT/$raw_path" ;;
    esac
    case "$file_path" in
      "$REPO_ROOT/tests/desktop/quickshell/qml/"*)
        printf '%s\0' "$file_path" >> "$test_tmp"
        ;;
      *)
        printf '%s\0' "$file_path" >> "$prod_tmp"
        ;;
    esac
  done
  if [ -s "$prod_tmp" ]; then
    xargs -0 sh -eu -c '
      script=$1
      root=$2
      shift 2
      QT_QMLLINT_INTERNAL_MODE=production exec sh "$script" --lint-only --root "$root" -- "$@"
    ' sh "$0" "$REPO_ROOT" < "$prod_tmp"
  fi
  if [ -s "$test_tmp" ]; then
    xargs -0 sh -eu -c '
      script=$1
      root=$2
      shift 2
      QT_QMLLINT_INTERNAL_MODE=test exec sh "$script" --lint-only --root "$root" -- "$@"
    ' sh "$0" "$REPO_ROOT" < "$test_tmp"
  fi
  exit 0
fi

set --
for file in $(find "$REPO_ROOT/symlinks/config/quickshell" -type f \( -name '*.qml' -o -name '*.js' \) | LC_ALL=C sort); do
  set -- "$@" "$file"
done
run_qmllint production "$@"
run_qmllint test \
  "$REPO_ROOT"/tests/desktop/quickshell/qml/tst_*.qml

if [ "$LINT_ONLY" -eq 1 ]; then
  exit 0
fi

runner=$(resolve_qmltestrunner || true)
if [ -z "$runner" ]; then
  echo "ERROR: qmltestrunner not found" >&2
  exit 1
fi

export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QML_DISABLE_DISK_CACHE=1
exec "$runner" -import "$REPO_ROOT/tests/desktop/quickshell/qml/mocks" \
  -input "$REPO_ROOT/tests/desktop/quickshell/qml"
