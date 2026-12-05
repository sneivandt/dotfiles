use anyhow::{Context as _, Result};
use std::path::Path;

use crate::infra::exec::Executor;

/// Create a symlink at `link` pointing to `target`.
pub(super) fn create_symlink(target: &Path, link: &Path, executor: &dyn Executor) -> Result<()> {
    #[cfg(unix)]
    {
        let _ = executor;
        crate::infra::fs::create_native_symlink(target, link, false).with_context(|| {
            format!(
                "creating symlink {} -> {}",
                link.display(),
                target.display()
            )
        })?;
        Ok(())
    }
    #[cfg(windows)]
    {
        create_symlink_windows(target, link, executor)
    }
}

#[cfg(any(windows, test))]
fn create_symlink_windows_with(
    target: &Path,
    link: &Path,
    is_dir: bool,
    create_native: impl FnOnce(&Path, &Path, bool) -> std::io::Result<()>,
    create_junction: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    if is_dir {
        match create_native(target, link, true) {
            Ok(()) => Ok(()),
            Err(e) => create_junction(target, link)
                .with_context(|| format!("directory symlink failed: {e}")),
        }
    } else {
        create_native(target, link, false).map_err(anyhow::Error::from)
    }
    .with_context(|| {
        format!(
            "creating symlink {} -> {} (enable Developer Mode or run as administrator)",
            link.display(),
            target.display()
        )
    })?;

    Ok(())
}

#[cfg(windows)]
fn create_symlink_windows(target: &Path, link: &Path, executor: &dyn Executor) -> Result<()> {
    create_symlink_windows_with(
        target,
        link,
        target.is_dir(),
        crate::infra::fs::create_native_symlink,
        |src, dst| create_junction(src, dst, executor),
    )
}

#[cfg(any(windows, test))]
fn is_link_like_attrs(
    path: &Path,
    file_attributes: u32,
    read_link: impl FnOnce(&Path) -> std::io::Result<std::path::PathBuf>,
) -> bool {
    file_attributes & 0x400 != 0 && read_link(path).is_ok()
}

#[cfg(windows)]
fn is_link_like_windows(path: &Path, meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    is_link_like_attrs(path, meta.file_attributes(), |p| std::fs::read_link(p))
}

/// Check if metadata represents a managed link-like entry.
#[cfg_attr(
    not(windows),
    expect(
        unused_variables,
        reason = "path is only needed to validate Windows reparse points"
    )
)]
pub(super) fn is_link_like(path: &Path, meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        is_link_like_windows(path, meta)
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

/// Create a Windows directory junction as a fallback for directory symlinks.
#[cfg(any(windows, test))]
pub(super) fn create_junction(target: &Path, link: &Path, executor: &dyn Executor) -> Result<()> {
    let link_arg = link.to_string_lossy();
    let target_arg = target.to_string_lossy();
    let result = crate::infra::exec::windows::CmdCommand::new("mklink")
        .arg("/J")
        .arg(link_arg.as_ref())
        .arg(target_arg.as_ref())
        .run_unchecked(executor)?;
    if result.success {
        Ok(())
    } else {
        Err(crate::engine::resource::ResourceError::command_failed(
            "mklink",
            format!(
                "create junction '{}' -> '{}': {}",
                link.display(),
                target.display(),
                command_output(&result)
            ),
        )
        .into())
    }
}

#[cfg(any(windows, test))]
fn command_output(result: &crate::infra::exec::ExecResult) -> String {
    let stdout = result.stdout.trim();
    let stderr = result.stderr.trim();
    match (stdout.is_empty(), stderr.is_empty()) {
        (true, true) => "no output".to_string(),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (false, false) => format!("{stdout}; {stderr}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::exec::{ExecError, ExecResult, MockExecutor};
    use std::path::PathBuf;

    #[test]
    fn command_output_formats_trimmed_stdout_stderr_and_empty_combinations() {
        assert_eq!(
            command_output(&ExecResult::failure("", "", None)),
            "no output"
        );
        assert_eq!(
            command_output(&ExecResult::failure("  \n", " \t ", Some(1))),
            "no output"
        );
        assert_eq!(
            command_output(&ExecResult::failure(" out \n", "  ", Some(1))),
            "out"
        );
        assert_eq!(
            command_output(&ExecResult::failure("  ", " err \n", Some(1))),
            "err"
        );
        assert_eq!(
            command_output(&ExecResult::failure(" out ", " err ", Some(1))),
            "out; err"
        );
    }

    #[test]
    fn is_link_like_attrs_checks_reparse_bit_before_reading_link() {
        let entry = Path::new("entry");
        assert!(!is_link_like_attrs(entry, 0x20, |_| {
            panic!("regular entry must not invoke read_link")
        }));
        assert!(is_link_like_attrs(entry, 0x400, |p| {
            assert_eq!(p, entry);
            Ok(PathBuf::from("dest"))
        }));
        assert!(is_link_like_attrs(entry, 0x410, |_| {
            Ok(PathBuf::from("dir-dest"))
        }));
        assert!(!is_link_like_attrs(entry, 0x400, |_| {
            Err(std::io::Error::from(std::io::ErrorKind::InvalidInput))
        }));
    }

    #[test]
    fn create_junction_invokes_mklink_and_reports_failures() {
        let target = Path::new("source_dir");
        let link = Path::new("link_dir");

        let mut ok_exec = MockExecutor::new();
        ok_exec
            .expect_execute()
            .once()
            .withf(|spec| {
                spec.program() == "cmd"
                    && !spec.is_checked()
                    && spec.windows_command_line().is_some_and(|cmd| {
                        cmd.contains("mklink")
                            && cmd.contains("/J")
                            && cmd.contains("link_dir")
                            && cmd.contains("source_dir")
                    })
            })
            .returning(|_| Ok(ExecResult::success("Junction created")));
        create_junction(target, link, &ok_exec).unwrap();

        let mut fail_exec = MockExecutor::new();
        fail_exec
            .expect_execute()
            .once()
            .returning(|_| Ok(ExecResult::failure("access denied", "", Some(1))));
        let err = create_junction(target, link, &fail_exec).unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("create junction 'link_dir' -> 'source_dir': access denied"),
            "{msg}"
        );

        let mut spawn_err_exec = MockExecutor::new();
        spawn_err_exec.expect_execute().once().returning(|_| {
            Err(ExecError::spawn(
                "cmd",
                std::io::Error::other("spawn failed"),
            ))
        });
        assert!(create_junction(target, link, &spawn_err_exec).is_err());
    }

    #[test]
    fn create_symlink_windows_with_handles_file_dir_and_junction_fallback() {
        let target = Path::new("target");
        let link = Path::new("link");

        // File symlink succeeds without calling junction fallback.
        create_symlink_windows_with(
            target,
            link,
            false,
            |t, l, is_dir| {
                assert_eq!((t, l, is_dir), (target, link, false));
                Ok(())
            },
            |_, _| panic!("file symlink must not fall back to junction"),
        )
        .unwrap();

        // File symlink failure wraps error with guidance and never creates a junction.
        let file_err = create_symlink_windows_with(
            target,
            link,
            false,
            |_, _, is_dir| {
                assert!(!is_dir);
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "privilege missing",
                ))
            },
            |_, _| panic!("file symlink failure must not fall back to junction"),
        )
        .unwrap_err();
        let file_msg = format!("{file_err:#}");
        assert!(
            file_msg.contains("creating symlink link -> target"),
            "{file_msg}"
        );
        assert!(file_msg.contains("privilege missing"), "{file_msg}");

        // Directory symlink succeeds natively without creating a junction.
        create_symlink_windows_with(
            target,
            link,
            true,
            |_, _, is_dir| {
                assert!(is_dir);
                Ok(())
            },
            |_, _| panic!("successful directory symlink must not create a junction"),
        )
        .unwrap();

        // Directory symlink failure falls back to junction and succeeds.
        let mut junction_called = false;
        create_symlink_windows_with(
            target,
            link,
            true,
            |_, _, is_dir| {
                assert!(is_dir);
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "no symlink privilege",
                ))
            },
            |t, l| {
                assert_eq!((t, l), (target, link));
                junction_called = true;
                Ok(())
            },
        )
        .unwrap();
        assert!(junction_called);

        // Both directory symlink and junction fail: both contexts preserved.
        let both_err = create_symlink_windows_with(
            target,
            link,
            true,
            |_, _, _| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "symlink denied",
                ))
            },
            |_, _| Err(anyhow::anyhow!("junction denied")),
        )
        .unwrap_err();
        let both_msg = format!("{both_err:#}");
        assert!(
            both_msg.contains("creating symlink link -> target"),
            "{both_msg}"
        );
        assert!(
            both_msg.contains("directory symlink failed: symlink denied"),
            "{both_msg}"
        );
        assert!(both_msg.contains("junction denied"), "{both_msg}");
    }
}
