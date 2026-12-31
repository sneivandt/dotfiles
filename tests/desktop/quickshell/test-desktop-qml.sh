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

resolve_qt_tool() {
  if [ -n "${QT_ROOT_DIR:-}" ] && [ -x "$QT_ROOT_DIR/bin/$1" ]; then
    printf '%s\n' "$QT_ROOT_DIR/bin/$1"
    return 0
  fi
  if [ -x "/usr/lib/qt6/bin/$1" ]; then
    printf '%s\n' "/usr/lib/qt6/bin/$1"
    return 0
  fi
  if command -v "${1}6" >/dev/null 2>&1; then
    command -v "${1}6"
    return 0
  fi
  candidate=$(command -v "$1") || return 1
  # Reject Qt 5 qmllint (e.g. /usr/bin/qmllint on Arch when qt5-declarative is installed).
  if [ "$1" = qmllint ]; then
    "$candidate" --help 2>&1 | grep -q -- --ignore-settings || return 1
  fi
  printf '%s\n' "$candidate"
}

linter=$(resolve_qt_tool qmllint || true)

run_qmllint() {
  mode=$1
  shift
  file_count=$#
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
  set -- "$linter" \
    -I "$REPO_ROOT/tests/desktop/quickshell/qml/mocks" \
    -I "$REPO_ROOT/symlinks/config/quickshell" \
    "$@"
  if [ "$file_count" -eq 0 ]; then
    find "$REPO_ROOT/symlinks/config/quickshell" -type f \( -name '*.qml' -o -name '*.js' \) \
      -exec "$@" {} +
  else
    "$@"
  fi
}

if [ -z "$linter" ]; then
  if [ "$LINT_ONLY" -eq 1 ]; then
    echo "ERROR: Qt 6 qmllint not found" >&2
    exit 1
  fi
  echo "ERROR: Qt 6 qmllint not found alongside qmltestrunner" >&2
  exit 1
fi

lint_selected() {
  mode=$1
  shift
  # The loop visits the original arguments; retain matching paths at the tail.
  for raw_path do
    shift
    case "$raw_path" in
      /*) file_path="$raw_path" ;;
      ./*) file_path="$REPO_ROOT/${raw_path#./}" ;;
      *) file_path="$REPO_ROOT/$raw_path" ;;
    esac
    case "$file_path" in
      "$REPO_ROOT/tests/desktop/quickshell/qml/"*) kind="test" ;;
      *) kind="production" ;;
    esac
    if [ "$kind" = "$mode" ]; then
      set -- "$@" "$file_path"
    fi
  done
  if [ "$#" -gt 0 ]; then
    run_qmllint "$mode" "$@"
  fi
}

if [ "$#" -gt 0 ]; then
  lint_selected production "$@"
  lint_selected test "$@"
  exit 0
fi

run_qmllint production
run_qmllint test \
  "$REPO_ROOT"/tests/desktop/quickshell/qml/tst_*.qml

if [ "$LINT_ONLY" -eq 1 ]; then
  exit 0
fi

runner=$(resolve_qt_tool qmltestrunner || true)
if [ -z "$runner" ]; then
  echo "ERROR: qmltestrunner not found" >&2
  exit 1
fi

export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QML_DISABLE_DISK_CACHE=1
exec "$runner" -import "$REPO_ROOT/tests/desktop/quickshell/qml/mocks" \
  -input "$REPO_ROOT/tests/desktop/quickshell/qml"
