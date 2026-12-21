use super::*;
use crate::infra::logging::Logger;
use crate::infra::logging::{MsgKind, Output, TaskEntry, TaskRecorder};
use crate::test_helpers::make_linux_context;
use std::path::PathBuf;

#[derive(Debug)]
struct SilentLog;

impl Output for SilentLog {
    fn emit(&self, _kind: MsgKind, _msg: std::borrow::Cow<'_, str>) {}
    fn debug_enabled(&self) -> bool {
        false
    }
}

impl TaskRecorder for SilentLog {
    fn record_task(&self, _task: TaskEntry) {}
}

#[test]
fn derived_paths_use_the_configured_root() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None);
    assert_eq!(ctx.root(), Path::new("/dotfiles"));
    assert_eq!(ctx.symlinks_dir(), Path::new("/dotfiles/symlinks"));
    assert_eq!(ctx.hooks_dir(), Path::new("/dotfiles/hooks"));
    assert!(!windows_can_create_symlinks(false, false));
    assert!(windows_can_create_symlinks(true, false));
    assert!(windows_can_create_symlinks(false, true));
    assert!(windows_can_create_symlinks(true, true));
}

#[test]
fn debug_keeps_context_diagnostics_without_rendering_http_or_environment_contents() {
    let http = crate::infra::github::tests::MockHttpClient::new(vec![Ok(
        b"private-response-sentinel".to_vec(),
    )]);
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None)
        .with_http(Arc::new(http))
        .with_env(
            crate::infra::env::MapEnv::new()
                .with("GH_TOKEN", "credential-sentinel")
                .into_handle(),
        );
    let debug = format!("{ctx:?}");
    assert!(debug.starts_with("Context {"), "{debug}");
    assert!(debug.contains("execution_policy:"), "{debug}");
    assert!(debug.contains("http: \"<dyn HttpClient>\""), "{debug}");
    assert!(!debug.contains("private-response-sentinel"), "{debug}");
    assert!(!debug.contains("credential-sentinel"), "{debug}");
}

#[test]
fn task_log_context_shares_paths_environment_and_cancellation() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), Some(PathBuf::from("/overlay")))
        .with_parallel(true);
    let new_log: Arc<dyn Log> = Arc::new(SilentLog);
    let ctx2 = ctx.with_log(Arc::clone(&new_log));
    assert!(Arc::ptr_eq(&ctx.shared, &ctx2.shared));
    assert_eq!(ctx2.overlay(), Some(Path::new("/overlay")));
    assert!(Arc::ptr_eq(&ctx2.log, &new_log));
    assert!(!Arc::ptr_eq(&ctx.log, &new_log));
    assert_eq!(ctx2.dry_run(), ctx.dry_run());
    assert!(ctx2.parallel());
    ctx2.cancellation_token().cancel();
    assert!(ctx.is_cancelled());
}

#[test]
fn shared_runtime_detaches_on_write_and_initializes_http_lazily_once() {
    use crate::infra::env::MapEnv;

    let ctx = make_linux_context(PathBuf::from("/dotfiles"), Some(PathBuf::from("/overlay")));
    let cloned = ctx.with_dry_run(true);
    assert!(Arc::ptr_eq(&ctx.shared, &cloned.shared));
    assert!(
        ctx.shared.http.get().is_none(),
        "default context construction must not eagerly allocate an HTTP client"
    );

    let with_home = ctx.with_home(PathBuf::from("/other-home"));
    assert!(!Arc::ptr_eq(&ctx.shared, &with_home.shared));
    assert_eq!(with_home.home(), Path::new("/other-home"));
    assert_ne!(ctx.home(), Path::new("/other-home"));

    let with_env = ctx.with_env(
        MapEnv::new()
            .with("DOTFILES_FIXTURE_MARKER", "isolated")
            .into_handle(),
    );
    assert!(!Arc::ptr_eq(&ctx.shared, &with_env.shared));
    assert_eq!(
        with_env.env().var("DOTFILES_FIXTURE_MARKER").as_deref(),
        Some("isolated")
    );
    assert_ne!(
        ctx.env().var("DOTFILES_FIXTURE_MARKER").as_deref(),
        Some("isolated")
    );

    let injected_http = Arc::new(crate::infra::github::tests::MockHttpClient::new(Vec::new()));
    let with_http = ctx.with_http(injected_http.clone());
    assert!(std::ptr::addr_eq(with_http.http(), injected_http.as_ref()));
    assert!(!Arc::ptr_eq(&ctx.shared, &with_http.shared));
    assert!(
        ctx.shared.http.get().is_none(),
        "injecting HTTP into a clone must not poison the original lazy slot"
    );

    let _ = ctx.http();
    assert!(
        ctx.shared.http.get().is_some(),
        "first http() access initializes the shared lazy slot"
    );
    assert!(
        std::ptr::addr_eq(ctx.http(), cloned.http()),
        "clones sharing the lazy slot observe the exact same HTTP client instance"
    );
}

#[test]
fn scoped_resources_use_a_separate_lock_and_inherit_claims() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None);
    let claim = AccessClaim::exclusive("fixture", "claimed");
    let claims = std::slice::from_ref(&claim);
    let (scoped, _task_guard) = ctx.scoped_access(vec![claim.clone()]).unwrap();
    let (nested, empty_guard) = scoped.scoped_access(Vec::new()).unwrap();
    drop(empty_guard);

    let unclaimed = AccessClaim::exclusive("fixture", "unclaimed");
    assert!(
        nested
            .validate_access(std::slice::from_ref(&unclaimed))
            .is_err()
    );
    assert!(nested.try_access(&[unclaimed]).is_err());
    assert!(ctx.try_access(claims).unwrap().is_none());
    let resource_guard = nested.try_access(claims).unwrap().unwrap();
    assert!(scoped.try_access(claims).unwrap().is_none());
    drop(resource_guard);
    assert!(scoped.try_access(claims).unwrap().is_some());

    assert!(!ctx.is_cancelled());
    assert!(!nested.is_cancelled());
    nested.cancellation_token().cancel();
    assert!(ctx.is_cancelled());
    assert!(scoped.wait_for_access().is_err());
    assert!(ctx.try_access(claims).unwrap().is_none());
}

#[test]
fn nested_non_empty_scoped_access_excludes_sibling_work_and_narrows_allowed_claims() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None);
    let claim_a = AccessClaim::exclusive("fixture", "a");
    let claim_b = AccessClaim::exclusive("fixture", "b");
    let claim_c = AccessClaim::exclusive("fixture", "c");

    let (parent, _parent_guard) = ctx
        .scoped_access(vec![claim_a.clone(), claim_b.clone()])
        .unwrap();
    assert!(parent.scoped_access(vec![claim_c]).is_err());

    let (child, child_guard) = parent.scoped_access(vec![claim_a.clone()]).unwrap();
    assert!(
        parent
            .try_access(std::slice::from_ref(&claim_a))
            .unwrap()
            .is_none(),
        "sibling work in parent scope must be excluded while child holds claim 'a'"
    );
    assert!(
        parent
            .try_access(std::slice::from_ref(&claim_b))
            .unwrap()
            .is_some(),
        "sibling work on independent claim 'b' remains unblocked"
    );
    assert!(
        child.validate_access(&[claim_b]).is_err(),
        "child scope narrows allowed claims to its own declaration"
    );
    assert!(
        child
            .try_access(std::slice::from_ref(&claim_a))
            .unwrap()
            .is_some(),
        "child scope provides an inner registry for its own resources"
    );

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let sibling_parent = &parent;
        let sibling_claim = claim_a.clone();
        scope.spawn(move || {
            let (_sibling_ctx, _sibling_guard) =
                sibling_parent.scoped_access(vec![sibling_claim]).unwrap();
            tx.send(()).unwrap();
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "sibling scoped_access must block until the active nested guard drops"
        );
        drop(child_guard);
        rx.recv_timeout(Duration::from_secs(5))
            .expect("sibling scoped_access acquires once the nested guard drops");
    });
    assert!(parent.try_access(&[claim_a]).unwrap().is_some());
}

#[test]
fn debug_fmt_skips_closure_when_debug_logging_is_disabled() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None).with_log(Arc::new(SilentLog));
    let called = std::sync::atomic::AtomicBool::new(false);
    ctx.debug_fmt(|| {
        called.store(true, std::sync::atomic::Ordering::SeqCst);
        "debug message".to_string()
    });
    assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn trace_fmt_is_lazy_and_writes_only_to_the_run_log() {
    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None);
    ctx.with_log(Arc::new(SilentLog))
        .trace_fmt(|| panic!("disabled tracing must not format the message"));

    let (log, _tmp, _guard) = crate::infra::logging::isolated_logger();
    let log = Arc::new(log);
    let ctx = ctx.with_log(log.clone());
    ctx.trace_fmt(|| "trace-only fixture".to_owned());
    let records = std::fs::read_to_string(log.log_path().unwrap()).unwrap();
    assert!(records.contains("trace-only fixture"), "{records}");
    assert!(log.captured_lines().is_empty());
}

#[test]
fn new_preserves_explicit_ci_overrides_and_environment_defaults() {
    use crate::infra::env::MapEnv;
    use crate::infra::platform::{Os, Platform};

    let platform = Platform {
        os: Os::Linux,
        is_arch: false,
        is_wsl: false,
    };
    let env = MapEnv::new()
        .with("HOME", "/home/injected")
        .with("CI", "1")
        .into_handle();

    for (override_ci, expected) in [(None, true), (Some(false), false), (Some(true), true)] {
        let ctx = Context::new(
            PathBuf::from("/dotfiles"),
            None,
            platform,
            Arc::new(Logger::test()),
            Arc::new(crate::infra::exec::ProcessExecutor::system()),
            Arc::clone(&env),
            ContextOpts {
                is_ci: override_ci,
                ..ContextOpts::default()
            },
        )
        .expect("context builds from the injected environment");

        assert_eq!(ctx.home(), Path::new("/home/injected"));
        assert_eq!(ctx.is_ci(), expected);
        assert_eq!(ctx.require_complete(), expected);
        assert_eq!(ctx.non_interactive(), expected);
        assert_eq!(
            ctx.with_ci(!expected).require_complete(),
            expected,
            "the legacy CI builder does not reset other policy choices"
        );
    }
}

#[test]
fn new_fails_when_the_injected_environment_has_no_home() {
    use crate::infra::env::MapEnv;
    use crate::infra::platform::{Os, Platform};

    let platform = Platform {
        os: Os::Linux,
        is_arch: false,
        is_wsl: false,
    };

    let result = Context::new(
        PathBuf::from("/dotfiles"),
        None,
        platform,
        Arc::new(Logger::test()),
        Arc::new(crate::infra::exec::ProcessExecutor::system()),
        MapEnv::new().into_handle(),
        ContextOpts::default(),
    );

    assert!(result.is_err(), "HOME is unset in the injected environment");
}

#[test]
fn windows_home_prefers_userprofile_and_falls_back_to_home() {
    use crate::infra::env::MapEnv;
    use crate::infra::platform::{Os, Platform};

    for (env, expected) in [
        (
            MapEnv::new()
                .with("USERPROFILE", "C:/Users/fixture")
                .with("HOME", "/fallback"),
            Some("C:/Users/fixture"),
        ),
        (MapEnv::new().with("HOME", "/fallback"), Some("/fallback")),
        (MapEnv::new(), None),
    ] {
        let ctx = Context::new(
            "/fixture-repo".into(),
            None,
            Platform::new(Os::Windows, false),
            Arc::new(Logger::test()),
            Arc::new(crate::infra::exec::ProcessExecutor::system()),
            env.into_handle(),
            ContextOpts::default(),
        );
        match expected {
            Some(home) => assert_eq!(ctx.unwrap().home(), Path::new(home)),
            None => assert!(
                ctx.unwrap_err()
                    .to_string()
                    .contains("neither USERPROFILE nor HOME")
            ),
        }
    }
}

#[test]
fn home_paths_preserve_native_encoding_and_platform_precedence() {
    use crate::infra::env::MapEnv;
    use crate::infra::platform::Os;

    #[cfg(unix)]
    let home = {
        use std::os::unix::ffi::OsStringExt as _;
        std::ffi::OsString::from_vec(b"/home/fixture-\xff".to_vec())
    };
    #[cfg(windows)]
    let home = {
        use std::os::windows::ffi::OsStringExt as _;
        std::ffi::OsString::from_wide(
            &r"C:\Users\fixture-"
                .encode_utf16()
                .chain([0xd800])
                .collect::<Vec<_>>(),
        )
    };
    assert!(
        home.to_str().is_none(),
        "fixture must require native encoding"
    );

    for (os, env) in [
        (Os::Linux, MapEnv::new().with("HOME", &home)),
        (
            Os::Windows,
            MapEnv::new()
                .with("USERPROFILE", &home)
                .with("HOME", "different-home"),
        ),
        (Os::Windows, MapEnv::new().with("HOME", &home)),
    ] {
        let ctx = Context::new(
            "fixture-repo".into(),
            None,
            Platform::new(os, false),
            Arc::new(SilentLog),
            Arc::new(crate::infra::exec::ProcessExecutor::system()),
            env.into_handle(),
            ContextOpts::default(),
        )
        .expect("a native path must not be reported as an unset home variable");
        assert_eq!(
            ctx.home(),
            Path::new(&home),
            "{os:?}: path encoding must not select a different home"
        );
    }
}

#[test]
fn with_env_swaps_the_environment_without_touching_other_fields() {
    use crate::infra::env::MapEnv;

    let ctx = make_linux_context(PathBuf::from("/dotfiles"), None);
    let swapped = ctx.with_env(MapEnv::new().with("SHELL", "/bin/fish").into_handle());

    assert_eq!(swapped.env().var("SHELL"), Some("/bin/fish".to_string()));
    assert_eq!(swapped.root(), ctx.root());
    assert_eq!(swapped.home(), ctx.home());
}
