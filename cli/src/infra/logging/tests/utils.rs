use super::*;
use crate::infra::env::MapEnv;

#[cfg(unix)]
#[test]
fn new_log_directories_are_private_and_existing_parents_are_preserved() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = tempfile::tempdir().unwrap();
    fs::set_permissions(fixture.path(), fs::Permissions::from_mode(0o755)).unwrap();
    let dir = dotfiles_log_subdir(fixture.path()).unwrap();
    for path in [&dir, &fixture.path().join("dotfiles")] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    assert_eq!(
        fs::metadata(fixture.path()).unwrap().permissions().mode() & 0o777,
        0o755,
        "creating logs must not chmod an existing parent"
    );
    assert_eq!(dotfiles_log_subdir(fixture.path()), Some(dir));
}

#[test]
fn strip_ansi_removes_colors() {
    assert_eq!(strip_ansi("\x1b[31mERROR\x1b[0m hello"), "ERROR hello");
    assert_eq!(strip_ansi("no codes here"), "no codes here");
    assert_eq!(
        strip_ansi("\x1b[1;34m==>\x1b[0m \x1b[1mstage\x1b[0m"),
        "==> stage"
    );
}

#[test]
fn abbreviate_path_prefers_repo_root_then_home_and_falls_back_to_native() {
    let home = Path::new("/home/user");
    let root = Path::new("/home/user/src/dotfiles");

    assert_eq!(abbreviate_home(home, home), "~");
    assert_eq!(
        abbreviate_home(&home.join(".local").join("bin"), home),
        "~/.local/bin"
    );
    assert_eq!(
        abbreviate_home(Path::new("/etc/hosts"), home),
        Path::new("/etc/hosts").display().to_string()
    );
    assert_eq!(
        abbreviate_path(
            &root.join("symlinks").join("config").join("zsh"),
            Some(home),
            Some(root)
        ),
        "symlinks/config/zsh"
    );
    assert_eq!(
        abbreviate_path(root, Some(home), Some(root)),
        "~/src/dotfiles"
    );
    assert_eq!(
        abbreviate_path(
            &home.join(".config").join("powershell"),
            Some(home),
            Some(root)
        ),
        "~/.config/powershell"
    );
    assert_eq!(
        abbreviate_path(Path::new("/opt/tool"), Some(home), Some(root)),
        Path::new("/opt/tool").display().to_string()
    );
    assert_eq!(
        abbreviate_path(Path::new("/opt/tool"), None, None),
        Path::new("/opt/tool").display().to_string()
    );
}

#[test]
fn strip_ansi_handles_csi_sequences() {
    assert_eq!(strip_ansi("\x1b[2;5Htext"), "text");
    assert_eq!(strip_ansi("\x1b[2Jhello"), "hello");
    assert_eq!(strip_ansi("\x1b[Kworld"), "world");
    assert_eq!(strip_ansi("\x1b[31m\x1b[2JERROR\x1b[0m"), "ERROR");
    assert_eq!(strip_ansi("\x1bMtext"), "text");
    assert_eq!(strip_ansi("\x1b7text"), "text");
    assert_eq!(strip_ansi("\x1b8text"), "text");
}

#[test]
fn strip_ansi_empty_string() {
    assert_eq!(strip_ansi(""), "");
}

#[test]
fn strip_ansi_removes_character_set_designations_without_losing_text() {
    for (input, expected) in [
        ("\x1b(B\x1b[mplain", "plain"),
        ("before\x1b(0line art\x1b(Bafter", "beforeline artafter"),
        ("\x1b%G日本語", "日本語"),
        ("before\x1b(BB after", "beforeB after"),
        ("incomplete\x1b(", "incomplete"),
    ] {
        assert_eq!(strip_ansi(input), expected, "{input:?}");
    }
}

#[test]
fn strip_ansi_removes_osc_strings_and_preserves_visible_text() {
    for (name, input, expected) in [
        (
            "BEL hyperlink",
            "\x1b]8;;https://example.invalid\x07label\x1b]8;;\x07",
            "label",
        ),
        (
            "ST hyperlink",
            "\x1b]8;;https://example.invalid\x1b\\label\x1b]8;;\x1b\\",
            "label",
        ),
        ("title", "before\x1b]0;window title\x07after", "beforeafter"),
        (
            "backslash inside OSC",
            "before\x1b]0;C:\\temp\x07after",
            "beforeafter",
        ),
        (
            "escape without ST inside OSC",
            "before\x1b]0;title\x1bXsuffix\x07after",
            "beforeafter",
        ),
        (
            "mixed",
            "\x1b[31m\x1b]8;;url\x07label\x1b]8;;\x1b\\\x1b[0m",
            "label",
        ),
        (
            "unicode",
            "\x1b]8;;url\x07\u{65e5}\u{672c}\x1b]8;;\x07",
            "\u{65e5}\u{672c}",
        ),
        ("incomplete escape", "label\x1b", "label"),
        ("incomplete CSI", "label\x1b[31", "label"),
        ("incomplete OSC", "label\x1b]8;;url", "label"),
        ("incomplete ST", "label\x1b]8;;url\x1b", "label"),
        ("empty OSC", "before\x1b]\x07after", "beforeafter"),
    ] {
        assert_eq!(strip_ansi(input), expected, "{name}");
    }
}

#[test]
fn terminal_columns_returns_positive() {
    let cols = terminal_columns();
    assert!(
        cols > 0,
        "terminal_columns should always return a positive value"
    );
}

#[test]
fn terminal_columns_without_a_tty_respect_only_positive_widths() {
    for (value, expected) in [
        (Some("120"), 120),
        (Some("0"), 80),
        (Some("bad"), 80),
        (None, 80),
    ] {
        assert_eq!(fallback_columns(value), expected, "COLUMNS={value:?}");
    }
}

#[test]
fn unix_seconds_convert_to_utc_across_day_and_calendar_boundaries() {
    for (epoch, utc) in [
        (0, (1970, 1, 1, 0, 0, 0)),
        (86_399, (1970, 1, 1, 23, 59, 59)),
        (86_400, (1970, 1, 2, 0, 0, 0)),
        (946_684_799, (1999, 12, 31, 23, 59, 59)),
        (946_730_096, (2000, 1, 1, 12, 34, 56)),
        (951_786_123, (2000, 2, 29, 1, 2, 3)),
        (951_868_800, (2000, 3, 1, 0, 0, 0)),
        (983_408_523, (2001, 3, 1, 1, 2, 3)),
        (4_107_542_400, (2100, 3, 1, 0, 0, 0)),
        (13_574_563_200, (2400, 2, 29, 0, 0, 0)),
        (13_574_649_600, (2400, 3, 1, 0, 0, 0)),
    ] {
        assert_eq!(civil_from_epoch_secs(epoch), utc, "Unix timestamp {epoch}");
    }
}

#[test]
fn format_utc_datetime_us_has_microseconds() {
    let s = format_utc_datetime_us();
    assert!(s.ends_with('Z'), "should end with Z");
    assert!(s.contains('T'), "should contain T separator");
    // Find the decimal point and check 6 digits follow it
    let dot_pos = s.find('.').expect("should have decimal point");
    let after_dot = &s[dot_pos + 1..s.len() - 1]; // strip trailing Z
    assert_eq!(
        after_dot.len(),
        6,
        "should have 6 decimal digits for microseconds"
    );
}

#[test]
fn format_utc_compact_is_fixed_width_and_sortable() {
    let s = format_utc_compact();
    assert_eq!(s.len(), 16, "compact stamp should be YYYYMMDDTHHMMSSZ: {s}");
    assert!(s.ends_with('Z'), "compact stamp should end with Z: {s}");
    assert_eq!(
        s.chars().nth(8),
        Some('T'),
        "compact stamp should separate date and time with T: {s}"
    );
    assert!(
        s.chars()
            .filter(|c| *c != 'T' && *c != 'Z')
            .all(|c| c.is_ascii_digit()),
        "compact stamp should otherwise be digits: {s}"
    );
}

#[test]
fn log_dir_prefers_explicit_override() {
    let root = std::path::absolute("log-path-fixture").unwrap();
    let env = MapEnv::new()
        .with("DOTFILES_LOG_DIR", "explicit relative logs")
        .with("LOCALAPPDATA", root.join("local"))
        .with("XDG_STATE_HOME", root.join("state"));
    for windows in [false, true] {
        assert_eq!(
            log_dir_from(&env, windows),
            PathBuf::from("explicit relative logs"),
            "DOTFILES_LOG_DIR should be used verbatim"
        );
    }
}

#[test]
fn log_dir_uses_only_native_state_and_home_variables() {
    let root = std::path::absolute("log-path-fixture").unwrap();
    let local = root.join("local");
    let state = root.join("state");
    let userprofile = root.join("windows-home");
    let home = root.join("unix-home");
    let env = MapEnv::new()
        .with("LOCALAPPDATA", &local)
        .with("XDG_STATE_HOME", &state)
        .with("USERPROFILE", &userprofile)
        .with("HOME", &home);
    for (windows, expected, fallback) in [
        (true, local, userprofile.join("AppData").join("Local")),
        (false, state, home.join(".local").join("state")),
    ] {
        assert_eq!(
            log_dir_from(&env, windows),
            expected.join("dotfiles").join("logs")
        );
        for value in ["", "relative-state"] {
            let without_state = env
                .clone()
                .with("LOCALAPPDATA", value)
                .with("XDG_STATE_HOME", value);
            assert_eq!(
                log_dir_from(&without_state, windows),
                fallback.join("dotfiles").join("logs"),
                "windows={windows}, state={value:?}: use the native home fallback"
            );
        }
    }
}

#[test]
fn log_dir_ignores_foreign_and_relative_standard_paths() {
    let root = std::path::absolute("log-path-fixture").unwrap();
    for (windows, state_key, home_key) in [
        (false, "LOCALAPPDATA", "USERPROFILE"),
        (true, "XDG_STATE_HOME", "HOME"),
    ] {
        let foreign = MapEnv::new().with(state_key, &root).with(home_key, &root);
        assert_eq!(
            log_dir_from(&foreign, windows),
            PathBuf::from(".").join("dotfiles").join("logs")
        );
    }
    for windows in [false, true] {
        for value in ["", "relative"] {
            let env = MapEnv::new()
                .with("DOTFILES_LOG_DIR", "")
                .with("LOCALAPPDATA", value)
                .with("XDG_STATE_HOME", value)
                .with("USERPROFILE", value)
                .with("HOME", value);
            assert_eq!(
                log_dir_from(&env, windows),
                PathBuf::from(".").join("dotfiles").join("logs"),
                "windows={windows}, value={value:?}"
            );
        }
    }
}

#[test]
fn log_dir_preserves_non_unicode_environment_paths() {
    #[cfg(unix)]
    let name = {
        use std::os::unix::ffi::OsStringExt as _;
        std::ffi::OsString::from_vec(vec![0xff])
    };
    #[cfg(windows)]
    let name = {
        use std::os::windows::ffi::OsStringExt as _;
        std::ffi::OsString::from_wide(&[0xd800])
    };
    let path = std::path::absolute("log-path-fixture").unwrap().join(name);
    for windows in [false, true] {
        let explicit_env = MapEnv::new().with("DOTFILES_LOG_DIR", &path);
        assert_eq!(log_dir_from(&explicit_env, windows), path);
        let env = MapEnv::new()
            .with("LOCALAPPDATA", &path)
            .with("XDG_STATE_HOME", &path);
        assert_eq!(
            log_dir_from(&env, windows),
            path.join("dotfiles").join("logs")
        );
    }
}

#[test]
fn dotfiles_log_dir_readonly_matches_system_env_resolution() {
    let dir = dotfiles_log_dir_readonly();
    assert!(!dir.as_os_str().is_empty());
    assert_eq!(
        dir,
        log_dir_from(&SystemEnv, Platform::detect().is_windows())
    );
}

#[cfg(windows)]
#[test]
fn log_dir_preserves_windows_drive_unc_and_extended_paths() {
    for path in [r"C:\", r"\\server\share", r"\\?\C:\Users\Fixture"] {
        let env = MapEnv::new().with("LOCALAPPDATA", path);
        assert_eq!(
            log_dir_from(&env, true),
            PathBuf::from(path).join("dotfiles").join("logs")
        );
    }
}
