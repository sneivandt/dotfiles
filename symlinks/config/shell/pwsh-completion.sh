#!/bin/sh
# Shared POSIX completion bridge for PowerShell (.ps1) scripts in Bash and Zsh.
# Keep compatible with both Bash and Zsh and safe under `set -u` without
# altering caller shell options.

_dotfiles_pwsh_options() {
  printf '%s\n' \
    -Command \
    -ConfigurationFile \
    -ConfigurationName \
    -CustomPipeName \
    -EncodedCommand \
    -ExecutionPolicy \
    -File \
    -Help \
    -InputFormat \
    -Interactive \
    -Login \
    -NoExit \
    -NoLogo \
    -NonInteractive \
    -NoProfile \
    -OutputFormat \
    -SettingsFile \
    -Version \
    -WorkingDirectory
}

# Usage: _dotfiles_pwsh_complete_query <cmd> [prev_args...] <current_word>
# Exit codes:
#   0 - TabExpansion2 succeeded; TSV lines ("completion<TAB>tooltip") on stdout
#   1 - Not applicable or helper unavailable (fall back to default completion)
#   2 - Filesystem path position (delegate to native shell file completion)
#   3 - Completing pwsh's own options before a script
#   4 - Completing a .ps1 script filename for pwsh
_dotfiles_pwsh_complete_query() {
  if [ "$#" -lt 2 ]; then
    return 1
  fi

  # shellcheck disable=SC3043 # Sourced only by Bash and Zsh.
  local cmd="$1"
  shift
  # shellcheck disable=SC3043 # Sourced only by Bash and Zsh.
  local helper="${DOTFILES_PWSH_COMPLETER:-$HOME/.config/powershell/complete-script.ps1}"
  # shellcheck disable=SC3043 # Sourced only by Bash and Zsh.
  local expect_value=0 expect_file=0 found=0 script="" tok="" cur="" rc=0

  case "$cmd" in
    pwsh|*/pwsh|pwsh.exe|*/pwsh.exe)
      while [ "$#" -gt 1 ]; do
        tok=$1
        shift
        if [ "$expect_file" -eq 1 ]; then
          expect_file=0
          case "$tok" in
            *.[pP][sS]1)
              found=1
              script=$tok
              break
              ;;
            *)
              return 1
              ;;
          esac
        elif [ "$expect_value" -eq 1 ]; then
          expect_value=0
        else
          case "$tok" in
            -[fF]|-[fF][iI][lL][eE])
              expect_file=1
              ;;
            -[cC]|-[cC][oO][mM][mM][aA][nN][dD]|-[cC][wW][aA]|-[cC][oO][mM][mM][aA][nN][dD][wW][iI][tT][hH][aA][rR][gG][sS]|-[eE]|-[eE][cC]|-[eE][nN][cC][oO][dD][eE][dD][cC][oO][mM][mM][aA][nN][dD]|-[hH]|-\?|-[hH][eE][lL][pP]|--[hH][eE][lL][pP]|-[vV]|-[vV][eE][rR][sS][iI][oO][nN]|--[vV][eE][rR][sS][iI][oO][nN])
              return 1
              ;;
            -[wW][dD]|-[wW][oO][rR][kK][iI][nN][gG][dD][iI][rR][eE][cC][tT][oO][rR][yY]|-[eE][pP]|-[eE][xX][eE][cC][uU][tT][iI][oO][nN][pP][oO][lL][iI][cC][yY]|-[iI][fF]|-[iI][nN][pP][uU][tT][fF][oO][rR][mM][aA][tT]|-[oO][fF]|-[oO][uU][tT][pP][uU][tT][fF][oO][rR][mM][aA][tT]|-[sS][eE][tT][tT][iI][nN][gG][sS][fF][iI][lL][eE]|-[cC][oO][nN][fF][iI][gG][uU][rR][aA][tT][iI][oO][nN][nN][aA][mM][eE]|-[cC][oO][nN][fF][iI][gG][uU][rR][aA][tT][iI][oO][nN][fF][iI][lL][eE]|-[cC][uU][sS][tT][oO][mM][pP][iI][pP][eE][nN][aA][mM][eE]|-[wW]|-[wW][iI][nN][dD][oO][wW][sS][tT][yY][lL][eE])
              expect_value=1
              ;;
            -*)
              ;;
            *.[pP][sS]1)
              found=1
              script=$tok
              break
              ;;
            *)
              return 1
              ;;
          esac
        fi
      done

      if [ "$found" -eq 0 ]; then
        cur=$1
        if [ "$expect_file" -eq 1 ]; then
          return 4
        elif [ "$expect_value" -eq 1 ]; then
          return 2
        fi
        case "$cur" in
          -*) return 3 ;;
          *) return 4 ;;
        esac
      fi

      # pwsh -File resolves bare script names against cwd before PATH.
      case "$script" in
        */*) ;;
        *) [ -f "$script" ] && script="./$script" ;;
      esac
      ;;
    *.[pP][sS]1)
      script=$cmd
      ;;
    *)
      return 1
      ;;
  esac

  if [ ! -r "$helper" ] || ! command -v pwsh >/dev/null 2>&1; then
    return 1
  fi

  printf '%s\0' "$script" "$@" | pwsh -NoProfile -NonInteractive -File "$helper" 2>/dev/null || rc=$?
  return "$rc"
}
