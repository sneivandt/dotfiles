//! Git-state discovery: readiness checks, dry-run status, and remote SHA probing.
use anyhow::Result;
use std::path::Path;

use crate::engine::{Context, OperationState, TaskResult, TaskStats};
use crate::infra::exec::ExecError;

use super::git_command;
use super::models::{CheckedRepository, UpdateStatus, UpdateTarget, UpdateTargetKind};
use crate::infra::logging::OutputExt as _;

fn optional_git_output(
    ctx: &Context,
    root: &Path,
    args: &[&str],
    absent_code: i32,
) -> Result<Option<String>> {
    match ctx.executor().execute(git_command(ctx, root, args)) {
        Ok(result) => Ok(Some(result.stdout.trim().to_string())),
        Err(ExecError::NonZero { result, .. }) if result.code == Some(absent_code) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Build the list of repositories to consider for update (main + optional overlay).
pub(super) fn update_targets(ctx: &Context) -> Vec<UpdateTarget> {
    let mut targets = vec![UpdateTarget::new(
        UpdateTargetKind::Main,
        ctx.root().to_path_buf(),
    )];

    if let Some(overlay) = ctx.overlay()
        && overlay.join(".git").exists()
    {
        targets.push(UpdateTarget::new(
            UpdateTargetKind::Overlay,
            overlay.to_path_buf(),
        ));
    }

    targets
}

/// Check every update target and return the set that is ready to pull, or the
/// first blocked or inapplicable reason encountered.
pub(super) fn checked_repositories(
    ctx: &Context,
    signal: &super::RepositoryUpdateSignal,
) -> Result<OperationState<Vec<CheckedRepository>>> {
    let targets = update_targets(ctx);
    // A dirty or detached first checkout must not hide an unfinished merge in another.
    for target in &targets {
        super::recovery::MergeMarker::for_checkout(&target.root)
            .and_then(|marker| marker.ensure_clear(&target.root))
            .inspect_err(|_| signal.mark_recovery_required())?;
    }
    let mut repositories = Vec::with_capacity(targets.len());
    for target in targets {
        let Some(head_ref) =
            optional_git_output(ctx, &target.root, &["symbolic-ref", "--quiet", "HEAD"], 1)?
        else {
            let reason = target.reason("detached HEAD");
            ctx.log().info(format!("{reason}, skipping pull"));
            return Ok(OperationState::not_applicable(reason));
        };
        if worktree_has_local_changes(ctx, &target.root)? {
            return Ok(OperationState::blocked(
                target.reason("local changes present"),
            ));
        }
        repositories.push(CheckedRepository { target, head_ref });
    }
    Ok(OperationState::needs_run(repositories))
}

/// Produce a dry-run result by comparing HEAD against the known upstream SHA
/// without making any mutations.
pub(super) fn dry_run_repositories(
    ctx: &Context,
    repositories: &[CheckedRepository],
) -> Result<TaskResult> {
    let mut updates = Vec::new();
    for repository in repositories {
        match dry_run_update_status(ctx, repository)? {
            UpdateStatus::AlreadyCurrent => {}
            UpdateStatus::FastForward(_) => updates.push(&repository.target),
            UpdateStatus::Blocked(reason) => {
                return Ok(TaskResult::unmet(repository.target.reason(reason)));
            }
        }
    }

    for target in &updates {
        ctx.log().action(
            "update",
            target.description(),
            true,
            &target.dry_run_action(),
        );
    }
    Ok(if updates.is_empty() {
        TaskResult::Ok
    } else {
        TaskStats::new()
            .with_changed(u32::try_from(updates.len())?)
            .finish()
    })
}

/// Determine whether a pull would change HEAD by comparing it against the
/// upstream SHA without fetching.
fn dry_run_update_status(ctx: &Context, repository: &CheckedRepository) -> Result<UpdateStatus> {
    let root = &repository.target.root;
    let head = ctx
        .executor()
        .execute(git_command(ctx, root, &["rev-parse", "HEAD"]))?;
    let head = head.stdout.trim();
    let Some((remote, merge_ref)) = upstream(ctx, root, &repository.head_ref)? else {
        return Ok(UpdateStatus::Blocked("no upstream tracking branch"));
    };
    let Some(upstream) = remote_ref_sha(ctx, root, &remote, &merge_ref)? else {
        return Ok(UpdateStatus::Blocked("upstream branch not found on remote"));
    };
    if head == upstream {
        return compare_commits(ctx, &repository.target, head, &upstream);
    }
    let commit = format!("{upstream}^{{commit}}");
    let Some(commit) =
        optional_git_output(ctx, root, &["rev-parse", "--verify", "--quiet", &commit], 1)?
    else {
        return Ok(UpdateStatus::Blocked(
            "cannot determine fast-forward eligibility without fetching",
        ));
    };
    compare_commits(ctx, &repository.target, head, &commit)
}

pub(super) fn compare_commits(
    ctx: &Context,
    target: &UpdateTarget,
    head: &str,
    upstream: &str,
) -> Result<UpdateStatus> {
    if head == upstream {
        ctx.log()
            .debug(format!("{} already up to date", target.description()));
        return Ok(UpdateStatus::AlreadyCurrent);
    }
    let is_ancestor = |older: &str, newer: &str| {
        optional_git_output(
            ctx,
            &target.root,
            &["merge-base", "--is-ancestor", older, newer],
            1,
        )
        .map(|result| result.is_some())
    };
    Ok(if is_ancestor(head, upstream)? {
        UpdateStatus::FastForward(upstream.to_owned())
    } else if is_ancestor(upstream, head)? {
        UpdateStatus::Blocked("local branch is ahead of upstream")
    } else {
        UpdateStatus::Blocked("local branch diverged from upstream")
    })
}

/// Query the remote via `ls-remote` to get the SHA of `merge_ref` without
/// relying on cached `FETCH_HEAD`.
fn remote_ref_sha(
    ctx: &Context,
    root: &Path,
    remote: &str,
    merge_ref: &str,
) -> Result<Option<String>> {
    let Some(ls_remote) = optional_git_output(
        ctx,
        root,
        &[
            "ls-remote",
            "--exit-code",
            "--refs",
            "--",
            remote,
            merge_ref,
        ],
        2,
    )?
    else {
        return Ok(None);
    };

    Ok(ls_remote.lines().find_map(|line| {
        let (sha, reference) = line.split_once('\t')?;
        (reference == merge_ref).then(|| sha.to_owned())
    }))
}

pub(super) fn upstream(
    ctx: &Context,
    root: &Path,
    head_ref: &str,
) -> Result<Option<(String, String)>> {
    let branch = head_ref.strip_prefix("refs/heads/").unwrap_or(head_ref);
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");

    let Some(remote) = optional_git_output(ctx, root, &["config", "--get", &remote_key], 1)? else {
        return Ok(None);
    };
    let Some(merge_ref) = optional_git_output(ctx, root, &["config", "--get", &merge_key], 1)?
    else {
        return Ok(None);
    };

    if remote.is_empty() || merge_ref.is_empty() {
        return Ok(None);
    }
    let merge_ref = if merge_ref.starts_with("refs/") {
        merge_ref
    } else {
        format!("refs/heads/{merge_ref}")
    };
    Ok(Some((remote, merge_ref)))
}

/// Return `true` when tracked files in the worktree have uncommitted
/// modifications. Untracked files are intentionally ignored.
pub(super) fn worktree_has_local_changes(ctx: &Context, root: &Path) -> Result<bool> {
    let status = ctx.executor().execute(
        git_command(
            ctx,
            root,
            &["status", "--porcelain", "--untracked-files=no"],
        )
        .env("GIT_OPTIONAL_LOCKS", "0"),
    )?;

    Ok(!status.stdout.trim().is_empty())
}
