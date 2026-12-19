//! Git-state discovery: readiness checks, dry-run status, and remote SHA probing.
use anyhow::Result;
use std::path::Path;

use crate::engine::{Context, TaskResult, TaskStats};
use crate::infra::exec::ExecError;

use super::git_command;
use super::models::{
    CheckedRepository, CommitRelationship, RepositoryReadiness, RepositorySetReadiness,
    UpdateTarget, UpdateTargetKind,
};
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
) -> Result<RepositorySetReadiness> {
    let targets = update_targets(ctx);
    // A dirty or detached first checkout must not hide an unfinished merge in another.
    for target in &targets {
        super::recovery::MergeMarker::for_checkout(&target.root)
            .and_then(|marker| marker.ensure_clear(&target.root))
            .inspect_err(|_| signal.mark_recovery_required())?;
    }
    let mut repositories = Vec::with_capacity(targets.len());
    for target in targets {
        match check_repository_ready(ctx, target)? {
            RepositoryReadiness::Ready(repository) => repositories.push(repository),
            RepositoryReadiness::Blocked(reason) => {
                return Ok(RepositorySetReadiness::Blocked(reason));
            }
            RepositoryReadiness::NotApplicable(reason) => {
                return Ok(RepositorySetReadiness::NotApplicable(reason));
            }
        }
    }
    Ok(RepositorySetReadiness::Ready(repositories))
}

/// Verify that a single repository is on a branch and has no tracked-file
/// changes, returning a [`CheckedRepository`] when safe to proceed.
pub(super) fn check_repository_ready(
    ctx: &Context,
    target: UpdateTarget,
) -> Result<RepositoryReadiness> {
    // Skip when not on a branch (e.g. detached HEAD in CI checkouts).
    let head_ref = match ctx.executor().execute(git_command(
        ctx,
        &target.root,
        &["symbolic-ref", "--quiet", "HEAD"],
    )) {
        Ok(result) => result.stdout.trim().to_string(),
        Err(ExecError::NonZero { result, .. }) if result.code == Some(1) => {
            let reason = target.reason("detached HEAD");
            ctx.log().info(format!("{reason}, skipping pull"));
            return Ok(RepositoryReadiness::NotApplicable(reason));
        }
        Err(error) => return Err(error.into()),
    };

    // Refuse to pull when tracked files are dirty. Untracked files do not
    // block a fast-forward pull, so they should not prevent updates.
    if worktree_has_local_changes(ctx, &target.root)? {
        return Ok(RepositoryReadiness::Blocked(
            target.reason("local changes present"),
        ));
    }

    Ok(RepositoryReadiness::Ready(CheckedRepository {
        target,
        head_ref,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DryRunUpdateStatus {
    Known(CommitRelationship),
    NoUpstream,
    MissingRemoteRef,
    UnknownWithoutFetch,
}

/// Produce a dry-run result by comparing HEAD against the known upstream SHA
/// without making any mutations.
pub(super) fn dry_run_repositories(
    ctx: &Context,
    repositories: &[CheckedRepository],
) -> Result<TaskResult> {
    let mut updates = Vec::new();
    for repository in repositories {
        match dry_run_update_status(ctx, &repository.target.root, &repository.head_ref)? {
            DryRunUpdateStatus::Known(CommitRelationship::AlreadyCurrent) => {
                ctx.log().debug(format!(
                    "{} already up to date",
                    repository.target.description()
                ));
            }
            DryRunUpdateStatus::Known(CommitRelationship::WouldUpdate) => {
                updates.push(&repository.target);
            }
            DryRunUpdateStatus::Known(CommitRelationship::Ahead) => {
                return Ok(TaskResult::unmet(
                    repository
                        .target
                        .reason("local branch is ahead of upstream"),
                ));
            }
            DryRunUpdateStatus::Known(CommitRelationship::Diverged) => {
                return Ok(TaskResult::unmet(
                    repository
                        .target
                        .reason("local branch diverged from upstream"),
                ));
            }
            DryRunUpdateStatus::NoUpstream => {
                return Ok(TaskResult::unmet(
                    repository.target.reason("no upstream tracking branch"),
                ));
            }
            DryRunUpdateStatus::MissingRemoteRef => {
                return Ok(TaskResult::unmet(
                    repository
                        .target
                        .reason("upstream branch not found on remote"),
                ));
            }
            DryRunUpdateStatus::UnknownWithoutFetch => {
                return Ok(TaskResult::unmet(repository.target.reason(
                    "cannot determine fast-forward eligibility without fetching",
                )));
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
fn dry_run_update_status(ctx: &Context, root: &Path, head_ref: &str) -> Result<DryRunUpdateStatus> {
    let head = ctx
        .executor()
        .execute(git_command(ctx, root, &["rev-parse", "HEAD"]))?;
    let head = head.stdout.trim();
    let Some((remote, merge_ref)) = upstream(ctx, root, head_ref)? else {
        return Ok(DryRunUpdateStatus::NoUpstream);
    };
    let Some(upstream) = remote_ref_sha(ctx, root, &remote, &merge_ref)? else {
        return Ok(DryRunUpdateStatus::MissingRemoteRef);
    };
    if head == upstream {
        return Ok(DryRunUpdateStatus::Known(
            CommitRelationship::AlreadyCurrent,
        ));
    }
    let commit = format!("{upstream}^{{commit}}");
    let Some(commit) =
        optional_git_output(ctx, root, &["rev-parse", "--verify", "--quiet", &commit], 1)?
    else {
        return Ok(DryRunUpdateStatus::UnknownWithoutFetch);
    };
    compare_commits(ctx, root, head, &commit).map(DryRunUpdateStatus::Known)
}

pub(super) fn compare_commits(
    ctx: &Context,
    root: &Path,
    head: &str,
    upstream: &str,
) -> Result<CommitRelationship> {
    if head == upstream {
        return Ok(CommitRelationship::AlreadyCurrent);
    }
    let is_ancestor = |older: &str, newer: &str| {
        optional_git_output(ctx, root, &["merge-base", "--is-ancestor", older, newer], 1)
            .map(|result| result.is_some())
    };
    Ok(if is_ancestor(head, upstream)? {
        CommitRelationship::WouldUpdate
    } else if is_ancestor(upstream, head)? {
        CommitRelationship::Ahead
    } else {
        CommitRelationship::Diverged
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
