use super::*;

#[test]
fn discover_plans_creation_without_touching_the_target() {
    use crate::engine::{PlannedResource as _, PlannedState};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let source = root.join("source");
    let target = root.join("target");
    std::fs::write(&source, "managed content").unwrap();

    let create_resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );
    let PlannedState::Missing(create_plan) = create_resource.discover().unwrap() else {
        panic!("expected Missing state with Create plan");
    };
    assert_eq!(create_plan, target);
    assert_eq!(
        create_resource
            .pre_apply_warning_plan(&create_plan)
            .unwrap(),
        None
    );
    assert_eq!(create_resource.dry_run_preview_plan(&create_plan), None);
    assert!(target.symlink_metadata().is_err());

    assert_eq!(
        create_resource.apply_plan(create_plan).unwrap(),
        ResourceChange::Applied
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), source);
    assert_eq!(create_resource.discover().unwrap(), PlannedState::Correct);
}

#[test]
fn apply_plan_rejects_stale_create_plan_when_destination_or_source_changes() {
    use crate::engine::{PlannedResource as _, PlannedState};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let home = root.join("home");
    let sources = root.join("symlinks");
    let outside = root.join("outside");
    let source = sources.join("managed");
    let target = home.join("nested/target");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(&source, "managed").unwrap();
    std::fs::write(outside.join("secret"), "outside").unwrap();

    let resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    )
    .with_source_directory(sources)
    .with_display_roots(&home, &root);

    let discover_create = || {
        let state = resource.discover().unwrap();
        let PlannedState::Missing(plan) = state else {
            panic!("expected Missing plan, got {state:?}");
        };
        plan
    };

    // 1. Unmanaged file appears at target before apply_plan.
    let file_plan = discover_create();
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "user content").unwrap();
    let file_err = resource.apply_plan(file_plan).unwrap_err();
    assert_eq!(file_err.category(), "conflicting_state");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "user content");
    std::fs::remove_file(&target).unwrap();

    // 2. Unrelated symlink appears at target before apply_plan.
    let link_plan = discover_create();
    std::os::unix::fs::symlink(outside.join("secret"), &target).unwrap();
    let link_err = resource.apply_plan(link_plan).unwrap_err();
    assert_eq!(link_err.category(), "conflicting_state");
    assert_eq!(std::fs::read_link(&target).unwrap(), outside.join("secret"));
    std::fs::remove_file(&target).unwrap();

    // 3. Another writer already installed the exact managed symlink -> idempotent AlreadyCorrect.
    let converged_plan = discover_create();
    std::os::unix::fs::symlink(&source, &target).unwrap();
    assert_eq!(
        resource.apply_plan(converged_plan).unwrap(),
        ResourceChange::AlreadyCorrect
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), source);
    std::fs::remove_file(&target).unwrap();

    // 4. Source is retargeted outside the symlinks directory after discovery.
    let retargeted_source_plan = discover_create();
    std::fs::remove_file(&source).unwrap();
    std::os::unix::fs::symlink(outside.join("secret"), &source).unwrap();
    let src_err = resource.apply_plan(retargeted_source_plan).unwrap_err();
    assert_eq!(src_err.category(), "conflicting_state");
    assert!(
        format!("{src_err:#}").contains("outside its symlinks directory"),
        "{src_err:#}"
    );
    assert!(target.symlink_metadata().is_err());
    std::fs::remove_file(&source).unwrap();
    std::fs::write(&source, "managed").unwrap();

    // 5. Target parent is swapped for a symlink redirecting outside home after discovery.
    let redirected_parent_plan = discover_create();
    std::fs::remove_dir(target.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&outside, target.parent().unwrap()).unwrap();
    let redirect_err = resource.apply_plan(redirected_parent_plan).unwrap_err();
    assert!(
        format!("{redirect_err:#}").contains("allow_external_target"),
        "{redirect_err:#}"
    );
    assert!(!outside.join("target").exists());

    // 6. Target parent is swapped for a symlink to a different directory inside home.
    let alt_dir = home.join("other-dir");
    std::fs::create_dir(&alt_dir).unwrap();
    std::fs::remove_file(target.parent().unwrap()).unwrap();
    let moved_parent_plan = discover_create();
    std::os::unix::fs::symlink(&alt_dir, target.parent().unwrap()).unwrap();
    let moved_err = resource.apply_plan(moved_parent_plan).unwrap_err();
    assert_eq!(moved_err.category(), "conflicting_state");
    assert!(
        format!("{moved_err:#}").contains("changed since discovery"),
        "{moved_err:#}"
    );
    assert!(!alt_dir.join("target").exists());
}

#[test]
fn process_planned_resources_installs_and_preserves_conflicts() {
    use crate::engine::{ProcessOpts, process_planned_resources};
    use crate::test_helpers::{ContextBuilder, task_batch};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let sources = root.join("symlinks");
    let home = root.join("home");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::create_dir_all(&home).unwrap();

    let src_create = sources.join("create");
    let src_ok = sources.join("ok");
    let src_conflict = sources.join("conflict");
    for path in [&src_create, &src_ok, &src_conflict] {
        std::fs::write(path, "managed").unwrap();
    }

    let tgt_create = home.join(".create");
    let tgt_ok = home.join(".ok");
    let tgt_conflict = home.join(".conflict");
    std::os::unix::fs::symlink(&src_ok, &tgt_ok).unwrap();
    std::fs::write(&tgt_conflict, "keep user file").unwrap();

    let exec: Arc<dyn Executor> = Arc::new(crate::infra::exec::MockExecutor::new());
    let resources = || {
        vec![
            SymlinkResource::new(&src_create, &tgt_create, Arc::clone(&exec))
                .with_source_directory(sources.clone())
                .with_display_roots(&home, &root),
            SymlinkResource::new(&src_ok, &tgt_ok, Arc::clone(&exec))
                .with_source_directory(sources.clone())
                .with_display_roots(&home, &root),
            SymlinkResource::new(&src_conflict, &tgt_conflict, Arc::clone(&exec))
                .with_source_directory(sources.clone())
                .with_display_roots(&home, &root),
        ]
    };

    let ctx = ContextBuilder::new(root.clone())
        .overlay(None)
        .build()
        .with_home(home.clone());

    let dry = process_planned_resources(
        &ctx.with_dry_run(true),
        resources(),
        &ProcessOpts::strict("link"),
    )
    .unwrap();
    let dry_stats = task_batch(&dry);
    assert_eq!(dry_stats.changed_count(), 1);
    assert_eq!(dry_stats.already_ok_count(), 1);
    assert_eq!(dry_stats.failed_count(), 1);
    assert!(tgt_create.symlink_metadata().is_err());

    let real = process_planned_resources(&ctx, resources(), &ProcessOpts::strict("link")).unwrap();
    let real_stats = task_batch(&real);
    assert_eq!(real_stats.changed_count(), 1);
    assert_eq!(real_stats.already_ok_count(), 1);
    assert_eq!(real_stats.failed_count(), 1);
    assert_eq!(std::fs::read_link(&tgt_create).unwrap(), src_create);
    assert_eq!(std::fs::read_link(&tgt_ok).unwrap(), src_ok);
    assert_eq!(
        std::fs::read_to_string(&tgt_conflict).unwrap(),
        "keep user file"
    );
}
