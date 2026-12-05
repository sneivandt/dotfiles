"""Isolated Bash and Zsh completion tests for PowerShell (.ps1) scripts."""

from pathlib import Path
import shlex
import shutil

from shell_config_tests.base import ROOT, ShellConfigTestCase

SAMPLE_SCRIPT = """\
#!/usr/bin/env pwsh
[CmdletBinding()]
param(
    [ValidateSet("dev", "prod", "staging env", "it's")]
    [string]$Env,
    [ArgumentCompleter({
        param($commandName, $parameterName, $wordToComplete, $commandAst, $fakeBoundParameters)
        @("apple", "apricot", "banana", "red apple") |
            Where-Object { $_ -like "$wordToComplete*" }
    })]
    [string]$Fruit,
    [ArgumentCompleter({ @("one", "two", "three") })]
    [string]$Unfiltered,
    [ArgumentCompletions("alpha", "beta", "gamma delta")]
    [string]$Item,
    [string]$Name,
    [string]$Path,
    [switch]$Force
)
"""


class PowerShellCompletionTests(ShellConfigTestCase):
    def install_pwsh_completion_files(self):
        shell_dir = self.home / ".config/shell"
        bash_dir = self.home / ".config/bash"
        ps_dir = self.home / ".config/powershell"
        for directory in (shell_dir, bash_dir, ps_dir):
            directory.mkdir(parents=True, exist_ok=True)
        (shell_dir / "pwsh-completion.sh").symlink_to(
            ROOT / "symlinks/config/shell/pwsh-completion.sh"
        )
        (bash_dir / "completion.bash").symlink_to(ROOT / "symlinks/config/bash/completion.bash")
        (ps_dir / "complete-script.ps1").symlink_to(
            ROOT / "symlinks/config/powershell/complete-script.ps1"
        )

    def require_pwsh(self) -> Path:
        pwsh = shutil.which("pwsh")
        self.assertIsNotNone(pwsh, "pwsh is required for PowerShell completion coverage")
        pwsh_dir = str(Path(pwsh).parent)
        path_entries = self.env["PATH"].split(":")
        if pwsh_dir not in path_entries:
            self.env["PATH"] = pwsh_dir + ":" + self.env["PATH"]
        return Path(pwsh)

    def write_sample_script(self, rel_path: str = "my script.ps1") -> Path:
        return self.write(self.fixture / rel_path, SAMPLE_SCRIPT, executable=True)

    def test_startup_registers_lazily_without_spawning_pwsh(self):
        self.prepare_completion()
        self.install_pwsh_completion_files()
        marker = self.fixture / "pwsh-spawned"
        fake_bin = self.fixture / "fake-bin"
        self.write(
            fake_bin / "pwsh",
            f'#!/bin/sh\ntouch "{marker}"\nexit 99\n',
            executable=True,
        )
        self.env["PATH"] = str(fake_bin) + ":" + self.env["PATH"]

        self.run_shell(
            "setopt extendedglob\n"
            'source "$ROOT/symlinks/config/zsh/completion.zsh" || exit $?\n'
            "[[ ${_comps[pwsh]} == _pwsh_complete ]]\n"
            "[[ ${_patcomps[*.[pP][sS]1]} == _pwsh_complete ]]\n",
            shell="zsh",
        )
        self.run_shell(
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            '[[ $(complete -p pwsh) == *"_pwsh_bash_complete"* ]]\n'
            '[[ $(complete -p -D) == *"_pwsh_bash_default_complete"* ]]\n',
            shell="bash",
        )
        self.assertFalse(marker.exists(), "shell startup must never spawn pwsh")

    def test_missing_pwsh_skips_registration_in_bash_and_zsh(self):
        self.prepare_completion()
        self.install_pwsh_completion_files()
        # Restrict PATH to a clean directory without pwsh.
        clean_bin = self.fixture / "no-pwsh-bin"
        clean_bin.mkdir()
        for tool in ("bash", "zsh", "mkdir", "touch", "rm", "mv", "mktemp", "awk"):
            resolved = shutil.which(tool)
            if resolved:
                (clean_bin / tool).symlink_to(resolved)
        self.env["PATH"] = str(clean_bin)

        self.run_shell(
            "setopt extendedglob\n"
            'source "$ROOT/symlinks/config/zsh/completion.zsh" || exit $?\n'
            "(( ! ${+_comps[pwsh]} ))\n"
            "(( ! ${+_patcomps[*.[pP][sS]1]} ))\n",
            shell="zsh",
        )
        self.run_shell(
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            "! complete -p pwsh >/dev/null 2>&1\n"
            "! complete -p -D >/dev/null 2>&1\n",
            shell="bash",
        )

    def test_bash_default_wrapper_preserves_prior_loader_and_is_idempotent(self):
        self.install_pwsh_completion_files()
        fake_bin = self.fixture / "fake-bin"
        self.write(fake_bin / "pwsh", "#!/bin/sh\nexit 0\n", executable=True)
        self.env["PATH"] = str(fake_bin) + ":" + self.env["PATH"]

        result = self.run_shell(
            "_fixture_loader() {\n"
            '  printf "LOADER:%s\\n" "$1"\n'
            "  return 124\n"
            "}\n"
            "complete -D -o bashdefault -F _fixture_loader\n"
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            "[[ $_PWSH_BASH_PREV_DEFAULT_FUNC == _fixture_loader ]]\n"
            "rc=0\n"
            "_pwsh_bash_default_complete somecmd arg1 somecmd || rc=$?\n"
            'printf "RC=%d\\n" "$rc"\n',
            shell="bash",
        )
        self.assertEqual(result.stdout.splitlines(), ["LOADER:somecmd", "RC=124"])

    def test_pwsh_flags_and_script_filename_complete_without_spawning_pwsh(self):
        self.install_pwsh_completion_files()
        marker = self.fixture / "pwsh-spawned"
        fake_bin = self.fixture / "fake-bin"
        self.write(fake_bin / "pwsh", f'#!/bin/sh\ntouch "{marker}"\nexit 99\n', executable=True)
        self.env["PATH"] = str(fake_bin) + ":" + self.env["PATH"]
        self.write(self.fixture / "alpha.ps1", "# fixture\n")
        self.write(self.fixture / "notes.txt", "fixture\n")

        result = self.run_shell(
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            "COMP_WORDS=(pwsh -NoP)\n"
            "COMP_CWORD=1\n"
            "_pwsh_bash_complete pwsh -NoP pwsh\n"
            'printf "FLAGS:%s\\n" "${COMPREPLY[*]}"\n'
            'COMP_WORDS=(pwsh "")\n'
            "COMP_CWORD=1\n"
            '_pwsh_bash_complete pwsh "" pwsh\n'
            'printf "FILES:%s\\n" "${COMPREPLY[*]}"\n'
            'COMP_WORDS=(pwsh -Command "Get-Date" -)\n'
            "COMP_CWORD=3\n"
            "_pwsh_bash_complete pwsh - Get-Date\n"
            'printf "CMD:%s\\n" "${COMPREPLY[*]}"\n',
            shell="bash",
        )
        lines = result.stdout.splitlines()
        self.assertEqual(lines[0], "FLAGS:-NoProfile")
        self.assertIn("alpha.ps1", lines[1])
        self.assertNotIn("notes.txt", lines[1])
        self.assertEqual(lines[2], "CMD:")
        self.assertFalse(
            marker.exists(),
            "pwsh flags, script listing, and -Command must not fork pwsh",
        )

    def test_bash_completes_direct_and_pwsh_scripts_with_spaces_quotes_and_colons(self):
        self.require_pwsh()
        self.install_pwsh_completion_files()
        self.write_sample_script("my script.ps1")
        self.write_sample_script("bare.ps1")
        injected = self.fixture / "injected"
        quoted_injected = shlex.quote(str(injected))

        result = self.run_shell(
            'source "$HOME/.config/bash/completion.bash" || exit $?\n'
            # Direct execution with spaces in path and injection payload in prior arg
            f"COMP_WORDS=('./my\\ script.ps1' -Name '$(touch {quoted_injected})' -Fo)\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' -Fo x\n"
            'printf "DIRECT_PARAM:%s\\n" "${COMPREPLY[*]}"\n'
            # ValidateSet values containing spaces and single quotes
            "COMP_WORDS=('./my\\ script.ps1' -Env s)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' s -Env\n"
            'printf "SPACE_VAL:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Env i)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' i -Env\n"
            'printf "QUOTE_VAL:%s\\n" "${COMPREPLY[*]}"\n'
            # Invalid ValidateSet prefix stays empty (no filename pollution)
            "COMP_WORDS=('./my\\ script.ps1' -Env z)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' z -Env\n"
            'printf "INVALID_VAL:%s\\n" "${COMPREPLY[*]}"\n'
            # Colon-separated parameter value (Bash splits on ':' in COMP_WORDBREAKS)
            'COMP_WORDBREAKS=" \t\n\\"\'><=;|&(:"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Env : d)\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' d :\n"
            'printf "COLON_VAL:%s\\n" "${COMPREPLY[*]}"\n'
            # Quoted script path in direct invocation
            "COMP_WORDS=('\"./my script.ps1\"' -Fo)\n"
            "COMP_CWORD=1\n"
            "_pwsh_bash_default_complete '\"./my script.ps1\"' -Fo '\"./my script.ps1\"'\n"
            'printf "QUOTED_SCRIPT:%s\\n" "${COMPREPLY[*]}"\n'
            # ArgumentCompleter and ArgumentCompletions with typed prefixes
            "COMP_WORDS=('./my\\ script.ps1' -Fruit b)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' b -Fruit\n"
            'printf "AC_PREFIX:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Fruit \"'red a\")\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' \"'red a\" -Fruit\n"
            'printf "AC_SPACE:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Fruit : b)\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' b :\n"
            'printf "AC_COLON:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Item g)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' g -Item\n"
            'printf "COMPLETIONS_ATTR:%s\\n" "${COMPREPLY[*]}"\n'
            # Unfiltered ArgumentCompleter still narrows to matching candidates
            "COMP_WORDS=('./my\\ script.ps1' -Unfiltered tw)\n"
            "COMP_CWORD=2\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' tw -Unfiltered\n"
            'printf "UNFILTERED:%s\\n" "${COMPREPLY[*]}"\n'
            # Switch colon values complete cleanly without leaking helper variables
            "COMP_WORDS=('./my\\ script.ps1' -Force : t)\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' t :\n"
            'printf "SWITCH_BARE:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Force : '$t')\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' '$t' :\n"
            'printf "SWITCH_DOLLAR:%s\\n" "${COMPREPLY[*]}"\n'
            "COMP_WORDS=('./my\\ script.ps1' -Force : '$r')\n"
            "COMP_CWORD=3\n"
            "_pwsh_bash_default_complete './my\\ script.ps1' '$r' :\n"
            'printf "SWITCH_NO_LEAK:%s\\n" "${COMPREPLY[*]}"\n'
            # Injection payload in current word must also never execute
            f"COMP_WORDS=('./my\\ script.ps1' -Name '$(touch {quoted_injected})')\n"
            "COMP_CWORD=2\n"
            f"_pwsh_bash_default_complete './my\\ script.ps1' '$(touch {quoted_injected})' -Name\n"
            'printf "INJECT_CUR:%s\\n" "${COMPREPLY[*]}"\n'
            # Invoking bare filename via `pwsh -NoProfile -File bare.ps1`
            "COMP_WORDS=(pwsh -NoProfile -File bare.ps1 -En)\n"
            "COMP_CWORD=4\n"
            "_pwsh_bash_complete pwsh -En bare.ps1\n"
            'printf "PWSH_BARE:%s\\n" "${COMPREPLY[*]}"\n',
            shell="bash",
        )
        output = dict(line.split(":", 1) for line in result.stdout.splitlines())
        self.assertEqual(output["DIRECT_PARAM"], "-Force")
        self.assertEqual(output["SPACE_VAL"], r"staging\ env")
        self.assertEqual(output["QUOTE_VAL"], r"it\'s")
        self.assertEqual(output["INVALID_VAL"], "")
        self.assertEqual(output["COLON_VAL"], "dev")
        self.assertEqual(output["QUOTED_SCRIPT"], "-Force")
        self.assertEqual(output["AC_PREFIX"], "banana")
        self.assertEqual(output["AC_SPACE"], "'red apple'")
        self.assertEqual(output["AC_COLON"], "banana")
        self.assertEqual(output["COMPLETIONS_ATTR"], r"gamma\ delta")
        self.assertEqual(output["UNFILTERED"], "two")
        self.assertEqual(output["SWITCH_BARE"], "true")
        self.assertEqual(output["SWITCH_DOLLAR"], r"\$true")
        self.assertEqual(output["SWITCH_NO_LEAK"], "")
        self.assertEqual(output["PWSH_BARE"], "-Env")
        self.assertFalse(
            injected.exists(),
            "completion must never execute shell/PowerShell payloads",
        )

    def test_zsh_completes_direct_and_pwsh_scripts_interactively(self):
        self.require_pwsh()
        self.prepare_completion()
        self.install_pwsh_completion_files()
        self.write_sample_script("my script.ps1")
        self.write_sample_script("bare.ps1")
        self.write(self.home / ".bashrc", "")

        self.env["ZDOTDIR"] = str(self.home)
        self.write(
            self.home / ".zshrc",
            "setopt extendedglob\n"
            "completion_dirs=(${^fpath}/compinit(N:h))\n"
            'fpath=("$completion_dirs[1]" "$completion_dirs[1]"/*(/N))\n'
            'source "$ROOT/symlinks/config/zsh/completion.zsh" || exit $?\n'
            'PS1="READY>"\n'
            'capture-buffer() { print -r -- "$BUFFER" > "$HOME/completed"; exit; }\n'
            "zle -N capture-buffer\n"
            'bindkey "^G" capture-buffer\n',
        )

        cases = [
            ("./my\\ script.ps1 -Fo", "./my\\ script.ps1 -Force "),
            ("./my\\ script.ps1 -fo", "./my\\ script.ps1 -Force "),
            ('"./my script.ps1" -Fo', '"./my script.ps1" -Force '),
            ("./my\\ script.ps1 -Env s", "./my\\ script.ps1 -Env staging\\ env "),
            ("./my\\ script.ps1 -Env env", "./my\\ script.ps1 -Env staging\\ env "),
            ("./my\\ script.ps1 -Env:d", "./my\\ script.ps1 -Env:dev "),
            ("./my\\ script.ps1 -Env:env", "./my\\ script.ps1 -Env:staging\\ env "),
            ("./my\\ script.ps1 -Env z", "./my\\ script.ps1 -Env z"),
            ("./my\\ script.ps1 -Fruit b", "./my\\ script.ps1 -Fruit banana "),
            ("./my\\ script.ps1 -Fruit 'red a", "./my\\ script.ps1 -Fruit 'red apple' "),
            ("./my\\ script.ps1 -Item g", "./my\\ script.ps1 -Item gamma\\ delta "),
            ("./my\\ script.ps1 -Force:t", "./my\\ script.ps1 -Force:true "),
            ("./my\\ script.ps1 -Force:\\$t", "./my\\ script.ps1 -Force:\\$true "),
            ("./my\\ script.ps1 -Force:\\$r", "./my\\ script.ps1 -Force:\\$r"),
            ("./my\\ script.ps1 -Path ~/.bash", "./my\\ script.ps1 -Path ~/.bashrc "),
            ("./my\\ script.ps1 -Path:./ba", "./my\\ script.ps1 -Path:./bare.ps1 "),
            ("pwsh -NoProfile -File bare.ps1 -En", "pwsh -NoProfile -File bare.ps1 -Env "),
        ]
        for typed, expected_buffer in cases:
            with self.subTest(typed=typed):
                completed = self.home / "completed"
                completed.unlink(missing_ok=True)
                self.run_shell(
                    "zmodload zsh/zpty || exit $?\n"
                    "zpty fixture zsh -di || exit $?\n"
                    'zpty -r fixture output "*READY>*" || exit $?\n'
                    f"zpty -w -n fixture {shlex.quote(typed)}$'\\t\\x07' || exit $?\n"
                    "while zpty -r fixture output; do :; done\n",
                    shell="zsh",
                )
                self.assertEqual(completed.read_text(), expected_buffer + "\n")
