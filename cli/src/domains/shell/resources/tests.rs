use super::*;
use crate::infra::env::MapEnv;
use crate::infra::exec::mock::{Expectation, Sequence, StrExpectation, eq};
use crate::infra::exec::{ExecError, MockExecutor};
use std::path::PathBuf;

const SYSTEM_ZSH: &str = "/usr/bin/zsh";

type CommandExpectation = Expectation<CommandSpec, Result<ExecResult, ExecError>>;

fn expect_path<'a>(
    mock: &'a mut MockExecutor,
    path: &str,
) -> &'a mut StrExpectation<anyhow::Result<PathBuf>> {
    mock.expect_which_path()
        .once()
        .with(eq(path))
        .returning(|program| Ok(PathBuf::from(program)))
}

fn expect_which<'a>(
    mock: &'a mut MockExecutor,
    program: &str,
    available: bool,
) -> &'a mut StrExpectation<bool> {
    mock.expect_which()
        .once()
        .with(eq(program))
        .return_const(available)
}

fn expect_command(
    mock: &mut MockExecutor,
    command: CommandSpec,
    result: Result<ExecResult, ExecError>,
) -> &mut CommandExpectation {
    mock.expect_execute()
        .once()
        .with(eq(command))
        .return_once(|_| result)
}

fn expect_success(
    mock: &mut MockExecutor,
    command: CommandSpec,
    stdout: impl Into<String>,
) -> &mut CommandExpectation {
    expect_command(mock, command, Ok(ExecResult::success(stdout)))
}

fn env_for(user: &str) -> Arc<dyn Env> {
    MapEnv::new().with("USER", user).into_handle()
}

fn passwd(user: &str, shell: &str) -> String {
    format!("{user}:x:1000:1000::/home/{user}:{shell}\n")
}

fn passwd_query(user: &str) -> CommandSpec {
    CommandSpec::new("getent")
        .args(&["passwd", user])
        .unchecked()
}

fn expect_login_shell<'a>(
    mock: &'a mut MockExecutor,
    user: &str,
    shell: &str,
) -> &'a mut CommandExpectation {
    expect_success(mock, passwd_query(user), passwd(user, shell))
}

fn sudo_probe() -> CommandSpec {
    CommandSpec::new("sudo")
        .args(&["-n", "-l", "--", "usermod", "-s", "/usr/bin/zsh", "stuart"])
        .unchecked()
}

fn sudo_usermod() -> CommandSpec {
    CommandSpec::new("sudo")
        .args(&["-n", "usermod", "-s", "/usr/bin/zsh", "stuart"])
        .env("LC_ALL", "C")
        .unchecked()
}

fn usermod(shell: &str, user: &str) -> CommandSpec {
    CommandSpec::new("usermod").args(&["-s", shell, user])
}

fn chsh(user: &str) -> CommandSpec {
    CommandSpec::new("chsh").args(&["-s", "/usr/bin/zsh", user])
}

#[test]
fn root_cannot_set_an_unregistered_login_shell() {
    let mut resource = DefaultShellResource::new(
        "zsh".into(),
        Arc::new(MockExecutor::new()),
        env_for("stuart"),
    )
    .with_root(true);
    resource.allowed_shells =
        RegisteredShells::Fixture("/bin/bash\n# /usr/bin/zsh\n/usr/local/bin/zsh\n");
    let error = resource.apply().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("is not registered in /etc/shells")
    );
}

#[test]
fn dry_run_fails_when_target_shell_is_unregistered_or_registry_is_missing() {
    use crate::engine::{ProcessOpts, process_resources};
    use crate::test_helpers::make_linux_context;

    let fixture = tempfile::tempdir_in(".").unwrap();
    let missing_registry = fixture.path().join("shells");

    for (current_shell, allowed_shells, expected_error) in [
        (
            "/bin/bash",
            RegisteredShells::Fixture("/bin/bash\n# /usr/bin/zsh\n/usr/local/bin/zsh\n"),
            "is not registered in /etc/shells",
        ),
        (
            "/bin/bash",
            RegisteredShells::File(missing_registry),
            "reading allowed login shells",
        ),
    ] {
        let mut mock = MockExecutor::new();
        expect_login_shell(&mut mock, "stuart", current_shell);
        let mut resource =
            DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("stuart"))
                .with_root(true);
        resource.allowed_shells = allowed_shells;

        let ctx = make_linux_context(PathBuf::from("/repo"), None).with_dry_run(true);
        let error =
            process_resources(&ctx, [resource], &ProcessOpts::strict("configure")).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains(expected_error),
            "expected dry-run failure containing {expected_error:?}, got {message:?}"
        );
    }
}

#[test]
fn repair_uses_the_registered_system_alias_and_converges_on_the_next_login() {
    let mut mock = MockExecutor::new();
    let mut sequence = Sequence::new();
    for (installed, mutate) in [(SYSTEM_ZSH, true), ("/bin/zsh", false)] {
        expect_login_shell(&mut mock, "kiosk", installed).in_sequence(&mut sequence);
        expect_which(&mut mock, installed, true).in_sequence(&mut sequence);
        if mutate {
            expect_path(&mut mock, "/bin/zsh").in_sequence(&mut sequence);
            expect_success(&mut mock, usermod("/bin/zsh", "kiosk"), "").in_sequence(&mut sequence);
        }
    }
    let mut resource =
        DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("kiosk")).with_root(true);
    resource.allowed_shells =
        RegisteredShells::Fixture("# site-managed shell list\n/bin/bash\n/bin/zsh\n");
    assert_eq!(
        resource.current_state().unwrap(),
        ResourceState::Incorrect {
            current: SYSTEM_ZSH.into()
        }
    );
    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
}

#[test]
fn missing_shell_registry_blocks_an_account_write_until_the_file_is_restored() {
    let fixture = tempfile::tempdir_in(".").unwrap();
    let path = fixture.path().join("shells");
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, "/bin/zsh");
    expect_success(&mut mock, usermod("/bin/zsh", "kiosk"), "");
    let mut resource =
        DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("kiosk")).with_root(true);
    resource.allowed_shells = RegisteredShells::File(path.clone());
    assert!(
        resource
            .apply()
            .unwrap_err()
            .to_string()
            .contains("reading allowed login shells")
    );
    assert!(!path.exists());
    let restored = "# restored administrator policy\n/bin/sh\n/bin/zsh\n";
    std::fs::write(&path, restored).unwrap();
    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
    assert_eq!(std::fs::read_to_string(path).unwrap(), restored);
}

#[test]
fn non_interactive_authentication_never_invokes_chsh() {
    for (sudo_present, probe_ok) in [(false, false), (true, false), (true, true)] {
        let mut seq = Sequence::new();
        let mut mock = MockExecutor::new();
        expect_path(&mut mock, "/usr/bin/zsh");
        expect_which(&mut mock, "sudo", sudo_present);
        if sudo_present {
            let probe = if probe_ok {
                ExecResult::success("/usr/bin/usermod -s /usr/bin/zsh stuart\n")
            } else {
                ExecResult::failure("", "", Some(1))
            };
            expect_command(&mut mock, sudo_probe(), Ok(probe)).in_sequence(&mut seq);
            if probe_ok {
                let denied = ExecResult::failure("", "sudo: a password is required\n", Some(1));
                expect_command(&mut mock, sudo_usermod(), Ok(denied)).in_sequence(&mut seq);
            }
        }
        let resource = DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("stuart"))
            .with_root(false)
            .with_interaction(false);
        assert!(
            matches!(resource.apply().unwrap(), ResourceChange::Unmet { reason } if reason.contains("authentication"))
        );
    }
}

#[test]
fn description_includes_shell_name() {
    let executor: Arc<dyn Executor> = Arc::new(crate::infra::exec::ProcessExecutor::system());
    let resource = DefaultShellResource::new("zsh".to_string(), executor, env_for("stuart"));
    assert_eq!(resource.description(), "default shell → zsh");
}

#[test]
fn current_state_reads_passwd_database_instead_of_shell_environment() {
    let mut mock = MockExecutor::new();
    expect_which(&mut mock, "/usr/bin/zsh", true);
    expect_login_shell(&mut mock, "stuart", "/usr/bin/zsh");
    let env = MapEnv::new()
        .with("USER", "stuart")
        .with("SHELL", "/bin/bash")
        .into_handle();
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env);

    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
}

#[test]
fn non_root_runuser_context_ignores_an_inherited_sudo_user() {
    let mut mock = MockExecutor::new();
    expect_which(&mut mock, "/usr/bin/zsh", true);
    expect_login_shell(&mut mock, "new-user", "/usr/bin/zsh");
    let env = MapEnv::new()
        .with("USER", "new-user")
        .with("SUDO_USER", "installer-operator")
        .into_handle();
    let resource =
        DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env).with_root(false);

    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
}

#[test]
fn current_state_treats_bin_and_usr_bin_shells_as_equivalent() {
    let mut mock = MockExecutor::new();
    expect_which(&mut mock, "/bin/zsh", true);
    expect_login_shell(&mut mock, "stuart", "/bin/zsh");
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"));

    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
}

#[test]
fn current_state_reports_different_account_shell() {
    let mut mock = MockExecutor::new();
    expect_login_shell(&mut mock, "stuart", "/bin/bash");
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"));

    assert_eq!(
        resource.current_state().unwrap(),
        ResourceState::Incorrect {
            current: "/bin/bash".to_string()
        }
    );
}

#[test]
fn unavailable_account_shell_is_repaired_and_converges() {
    use crate::engine::{ProcessOpts, process_resources};
    use crate::test_helpers::{make_linux_context, task_batch};

    for dry_run in [true, false] {
        let mut mock = MockExecutor::new();
        let mut sequence = Sequence::new();
        expect_login_shell(&mut mock, "stuart", "/removed/bin/zsh").in_sequence(&mut sequence);
        if !dry_run {
            expect_path(&mut mock, SYSTEM_ZSH);
            expect_which(&mut mock, "sudo", false);
            expect_success(&mut mock, chsh("stuart"), "").in_sequence(&mut sequence);
            expect_login_shell(&mut mock, "stuart", "/usr/bin/zsh").in_sequence(&mut sequence);
            expect_which(&mut mock, "/usr/bin/zsh", true);
        }
        let executor: Arc<dyn Executor> = Arc::new(mock);
        let ctx = make_linux_context(PathBuf::from("/repo"), None).with_dry_run(dry_run);
        let run = || {
            process_resources(
                &ctx,
                [DefaultShellResource::new(
                    "zsh".to_string(),
                    Arc::clone(&executor),
                    env_for("stuart"),
                )
                .with_root(false)
                .with_interaction(true)],
                &ProcessOpts::strict("configure"),
            )
            .unwrap()
        };

        assert_eq!(
            task_batch(&run()).changed_count(),
            1,
            "a removed or non-executable login shell needs repair; dry_run={dry_run}"
        );
        if !dry_run {
            assert_eq!(task_batch(&run()).already_ok_count(), 1);
        }
    }
}

#[test]
fn account_lookup_rejects_unusable_records_without_claiming_missing_state() {
    for (case, result, reason) in [
        ("no record", ExecResult::success(""), "no passwd entry"),
        (
            "different account",
            ExecResult::success(passwd("another-user", "/bin/zsh")),
            "no passwd entry",
        ),
        (
            "missing field",
            ExecResult::success("stuart:x:1000:1000:/home/stuart:/bin/zsh"),
            "no passwd entry",
        ),
        (
            "empty shell",
            ExecResult::success(passwd("stuart", "")),
            "no passwd entry",
        ),
        (
            "lookup failure",
            ExecResult::failure(" partial output \n", " database unavailable \n", Some(2)),
            "exit 2; stdout: partial output; stderr: database unavailable",
        ),
        (
            "terminated lookup",
            ExecResult::failure("", "", None),
            "terminated by signal; stdout: <empty>; stderr: <empty>",
        ),
    ] {
        let mut mock = MockExecutor::new();
        expect_command(&mut mock, passwd_query("stuart"), Ok(result));
        let resource =
            DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"));

        let state = resource.current_state().unwrap();
        assert!(
            matches!(state, ResourceState::Unknown { reason: ref actual } if actual.contains(reason)),
            "{case}: {state:?}"
        );
    }
}

#[test]
fn account_lookup_selects_target_user_after_unrelated_and_malformed_records() {
    let mut mock = MockExecutor::new();
    expect_which(&mut mock, "/usr/bin/zsh", true);
    expect_success(
        &mut mock,
        passwd_query("stuart"),
        format!(
            "malformed\n{}{}",
            passwd("another-user", "/bin/bash"),
            passwd("stuart", "/usr/bin/zsh")
        ),
    );
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"));

    assert_eq!(resource.current_state().unwrap(), ResourceState::Correct);
}

#[test]
fn account_selection_falls_back_without_consulting_the_host_environment() {
    for (case, root, user, logname, sudo_user, expected) in [
        ("root sudo user", true, "root", "login", "stuart", "stuart"),
        (
            "ignore sudo as user",
            false,
            "stuart",
            "login",
            "operator",
            "stuart",
        ),
        (
            "ignore root sudo user",
            true,
            "stuart",
            "login",
            "root",
            "stuart",
        ),
        (
            "ignore empty sudo user",
            true,
            "stuart",
            "login",
            "",
            "stuart",
        ),
        ("empty USER uses LOGNAME", false, "", "login", "", "login"),
    ] {
        let env = MapEnv::new()
            .with("USER", user)
            .with("LOGNAME", logname)
            .with("SUDO_USER", sudo_user)
            .into_handle();
        let resource =
            DefaultShellResource::new("zsh".to_string(), Arc::new(MockExecutor::new()), env)
                .with_root(root);
        assert_eq!(resource.target_user().unwrap(), expected, "{case}");
    }
    let resource = DefaultShellResource::new(
        "zsh".to_string(),
        Arc::new(MockExecutor::new()),
        MapEnv::new()
            .with("USER", "")
            .with("LOGNAME", "")
            .into_handle(),
    )
    .with_root(false);
    let error = resource.current_state().unwrap_err().to_string();
    assert!(error.contains("USER and LOGNAME are not set"), "{error}");
}

#[test]
fn root_install_context_uses_usermod_for_target_user() {
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, "/bin/sh");
    expect_success(&mut mock, usermod("/bin/sh", "stuart"), "");
    let env = MapEnv::new()
        .with("USER", "root")
        .with("SUDO_USER", "stuart")
        .into_handle();
    let resource = DefaultShellResource::new("sh".to_string(), Arc::new(mock), env).with_root(true);

    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
}

#[test]
fn non_interactive_install_accepts_command_scoped_sudo_usermod() {
    let mut seq = Sequence::new();
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, SYSTEM_ZSH);
    expect_which(&mut mock, "sudo", true);
    expect_success(&mut mock, sudo_probe(), "/usr/bin/usermod\n").in_sequence(&mut seq);
    expect_success(&mut mock, sudo_usermod(), "").in_sequence(&mut seq);
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
        .with_root(false);

    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
}

#[test]
fn interactive_context_falls_back_to_chsh() {
    for probe_ok in [false, true] {
        let mut seq = Sequence::new();
        let mut mock = MockExecutor::new();
        expect_path(&mut mock, SYSTEM_ZSH);
        expect_which(&mut mock, "sudo", true);
        let denied = ExecResult::failure("", "sudo: a password is required\n", Some(1));
        if probe_ok {
            expect_success(&mut mock, sudo_probe(), "/usr/bin/usermod\n").in_sequence(&mut seq);
            expect_command(&mut mock, sudo_usermod(), Ok(denied)).in_sequence(&mut seq);
        } else {
            expect_command(&mut mock, sudo_probe(), Ok(denied)).in_sequence(&mut seq);
        }
        expect_success(&mut mock, chsh("stuart"), "").in_sequence(&mut seq);
        let resource =
            DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
                .with_root(false)
                .with_interaction(true);

        assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
    }
}

#[test]
fn missing_sudo_falls_back_to_chsh_without_a_probe() {
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, SYSTEM_ZSH);
    expect_which(&mut mock, "sudo", false);
    expect_success(&mut mock, chsh("stuart"), "");
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
        .with_root(false)
        .with_interaction(true);

    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
}

#[test]
fn chsh_targets_resolved_fallback_account() {
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, SYSTEM_ZSH);
    expect_which(&mut mock, "sudo", false);
    expect_success(&mut mock, chsh("login-user"), "");
    let env = MapEnv::new()
        .with("USER", "")
        .with("LOGNAME", "login-user")
        .into_handle();
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env)
        .with_root(false)
        .with_interaction(true);

    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
}

#[test]
fn sudo_usermod_non_auth_failure_returns_error_without_chsh_fallback() {
    for allow_prompt in [false, true] {
        for (case, result, expected_fragment) in [
            (
                "exit 1 usermod error",
                ExecResult::failure("", "usermod: cannot lock /etc/passwd\n", Some(1)),
                "cannot lock /etc/passwd",
            ),
            (
                "non-1 usermod error",
                ExecResult::failure("", "usermod: user 'stuart' does not exist\n", Some(6)),
                "does not exist",
            ),
            (
                "signal termination",
                ExecResult::failure("", "sudo: a password is required\n", None),
                "exit -1",
            ),
        ] {
            let mut seq = Sequence::new();
            let mut mock = MockExecutor::new();
            expect_path(&mut mock, SYSTEM_ZSH);
            expect_which(&mut mock, "sudo", true);
            expect_success(&mut mock, sudo_probe(), "/usr/bin/usermod\n").in_sequence(&mut seq);
            expect_command(&mut mock, sudo_usermod(), Ok(result)).in_sequence(&mut seq);
            let resource =
                DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
                    .with_root(false)
                    .with_interaction(allow_prompt);

            let error = resource.apply().expect_err(&format!(
                "{case} (allow_prompt={allow_prompt}) must not fall back to chsh or unusable"
            ));
            assert!(
                matches!(
                    error,
                    crate::engine::resource::ResourceError::Exec {
                        source: ExecError::NonZero { .. }
                    }
                ),
                "{case}: unexpected error variant: {error:?}"
            );
            assert!(
                error.to_string().contains(expected_fragment),
                "{case}: {error}"
            );
        }
    }
}

#[test]
fn apply_propagates_account_mutation_failure() {
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, SYSTEM_ZSH);
    expect_command(
        &mut mock,
        usermod("/usr/bin/zsh", "stuart"),
        Err(ExecError::non_zero(
            "usermod -s /usr/bin/zsh stuart",
            ExecResult::failure("", "account database unavailable", Some(1)),
        )),
    );
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
        .with_root(true);

    let error = resource.apply().unwrap_err().to_string();
    assert!(error.contains("account database unavailable"), "{error}");
}

#[test]
fn account_lookup_spawn_failure_is_not_reported_as_missing_state() {
    let mut mock = MockExecutor::new();
    expect_command(
        &mut mock,
        passwd_query("stuart"),
        Err(ExecError::spawn(
            "getent",
            std::io::Error::other("account lookup could not start"),
        )),
    );
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
        .with_root(false);

    let error = resource.current_state().unwrap_err().to_string();
    assert!(error.contains("account lookup could not start"), "{error}");
}

#[test]
fn sudo_probe_spawn_failure_does_not_fall_back_to_interactive_chsh() {
    let mut mock = MockExecutor::new();
    expect_path(&mut mock, SYSTEM_ZSH);
    expect_which(&mut mock, "sudo", true);
    expect_command(
        &mut mock,
        sudo_probe(),
        Err(ExecError::spawn(
            "sudo",
            std::io::Error::other("sudo probe could not start"),
        )),
    );
    let resource = DefaultShellResource::new("zsh".to_string(), Arc::new(mock), env_for("stuart"))
        .with_root(false);

    let error = resource.apply().unwrap_err().to_string();
    assert!(error.contains("sudo probe could not start"), "{error}");
}

#[test]
fn target_user_rejects_option_like_and_malformed_account_names() {
    for bad in [
        "-f",
        "--help",
        "user:0",
        "user\nname",
        "user\rname",
        "user\0name",
    ] {
        let resource =
            DefaultShellResource::new("zsh".into(), Arc::new(MockExecutor::new()), env_for(bad))
                .with_root(true);
        let error = resource.current_state().unwrap_err().to_string();
        assert!(
            error.contains("invalid target account name"),
            "{bad:?}: {error}"
        );
    }
}

#[test]
fn registered_shell_falls_back_to_listed_alias_when_preferred_path_is_missing() {
    let mut mock = MockExecutor::new();
    let mut seq = Sequence::new();
    mock.expect_which_path()
        .once()
        .in_sequence(&mut seq)
        .withf(|program| program == SYSTEM_ZSH)
        .returning(|_| Err(anyhow::anyhow!("/usr/bin/zsh not found")));
    expect_path(&mut mock, "/bin/zsh").in_sequence(&mut seq);
    expect_success(&mut mock, usermod("/bin/zsh", "stuart"), "").in_sequence(&mut seq);
    let resource =
        DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("stuart")).with_root(true);

    assert_eq!(resource.apply().unwrap(), ResourceChange::Applied);
}

#[test]
fn registered_shell_reports_lookup_error_when_all_listed_paths_are_missing() {
    let mut mock = MockExecutor::new();
    let mut seq = Sequence::new();
    mock.expect_which_path()
        .once()
        .in_sequence(&mut seq)
        .withf(|program| program == SYSTEM_ZSH)
        .returning(|_| Err(anyhow::anyhow!("/usr/bin/zsh not found")));
    mock.expect_which_path()
        .once()
        .in_sequence(&mut seq)
        .withf(|program| program == "/bin/zsh")
        .returning(|_| Err(anyhow::anyhow!("/bin/zsh not found")));
    let resource =
        DefaultShellResource::new("zsh".into(), Arc::new(mock), env_for("stuart")).with_root(true);

    let error = resource.apply().unwrap_err().to_string();
    assert!(error.contains("/bin/zsh not found"), "{error}");
}
