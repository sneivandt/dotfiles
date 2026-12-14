use super::*;

#[test]
fn discover_classifies_create_and_migrate_legacy_plans_and_hooks() {
    use crate::engine::{PlannedResource as _, PlannedState};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let source = root.join("source");
    let legacy = root.join("legacy");
    let target = root.join("target");
    std::fs::write(&source, "managed content").unwrap();

    // 1. Missing target discovers a Create plan; hooks are read-only and apply_plan creates the link.
    let create_resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    );
    let PlannedState::Missing(create_plan) = create_resource.discover().unwrap() else {
        panic!("expected Missing state with Create plan");
    };
    assert_eq!(create_plan.target(), target.as_path());
    assert_eq!(create_plan.action(), &SymlinkAction::Create);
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

    // 2. Retired historical managed link discovers a MigrateLegacy plan and atomically migrates it.
    std::fs::remove_file(&target).unwrap();
    std::os::unix::fs::symlink(&legacy, &target).unwrap();
    let migrate_resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    )
    .with_legacy_source(Some(legacy.clone()));
    let PlannedState::Incorrect {
        current,
        plan: migrate_plan,
    } = migrate_resource.discover().unwrap()
    else {
        panic!("expected Incorrect state with MigrateLegacy plan");
    };
    assert!(
        current.contains("historical managed link"),
        "unexpected current description: {current}"
    );
    assert_eq!(migrate_plan.target(), target.as_path());
    assert_eq!(
        migrate_plan.action(),
        &SymlinkAction::MigrateLegacy {
            legacy_source: legacy,
        }
    );
    assert_eq!(
        migrate_resource
            .pre_apply_warning_plan(&migrate_plan)
            .unwrap(),
        None
    );
    assert_eq!(migrate_resource.dry_run_preview_plan(&migrate_plan), None);

    assert_eq!(
        migrate_resource.apply_plan(migrate_plan).unwrap(),
        ResourceChange::Applied
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), source);
    assert_eq!(
        std::fs::read_dir(&root).unwrap().count(),
        2,
        "migration must leave no staging or recovery directories behind"
    );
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
fn apply_plan_rejects_stale_migrate_legacy_plan_when_destination_or_legacy_source_changes() {
    use crate::engine::{PlannedResource as _, PlannedState};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let sources = root.join("symlinks");
    let outside = root.join("outside");
    let source = sources.join("current");
    let legacy = sources.join("retired");
    let target = root.join("target");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(&source, "managed").unwrap();
    std::fs::write(outside.join("other"), "other").unwrap();

    let resource = SymlinkResource::new(
        source.clone(),
        target.clone(),
        Arc::new(crate::infra::exec::MockExecutor::new()),
    )
    .with_source_directory(sources)
    .with_legacy_source(Some(legacy.clone()));

    let discover_migrate = || {
        if target.symlink_metadata().is_ok() {
            std::fs::remove_file(&target).unwrap();
        }
        std::os::unix::fs::symlink(&legacy, &target).unwrap();
        let state = resource.discover().unwrap();
        let PlannedState::Incorrect { plan, .. } = state else {
            panic!("expected Incorrect MigrateLegacy plan, got {state:?}");
        };
        plan
    };

    // 1. Target replaced by unmanaged regular file before apply_plan.
    let file_plan = discover_migrate();
    std::fs::remove_file(&target).unwrap();
    std::fs::write(&target, "user edit").unwrap();
    let file_err = resource.apply_plan(file_plan).unwrap_err();
    assert_eq!(file_err.category(), "conflicting_state");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "user edit");
    assert_eq!(
        std::fs::read_dir(&root).unwrap().count(),
        3,
        "rejected stale migration must not leave staging directories behind"
    );

    // 2. Target retargeted to an unrelated file before apply_plan.
    let other_link_plan = discover_migrate();
    std::fs::remove_file(&target).unwrap();
    std::os::unix::fs::symlink(outside.join("other"), &target).unwrap();
    let other_err = resource.apply_plan(other_link_plan).unwrap_err();
    assert_eq!(other_err.category(), "conflicting_state");
    assert_eq!(std::fs::read_link(&target).unwrap(), outside.join("other"));

    // 3. Target disappeared before apply_plan.
    let missing_plan = discover_migrate();
    std::fs::remove_file(&target).unwrap();
    let missing_err = resource.apply_plan(missing_plan).unwrap_err();
    assert_eq!(missing_err.category(), "conflicting_state");
    assert!(target.symlink_metadata().is_err());

    // 4. Legacy source reappeared on disk (no longer retired) before apply_plan.
    let unretired_plan = discover_migrate();
    std::fs::write(&legacy, "recreated legacy content").unwrap();
    let unretired_err = resource.apply_plan(unretired_plan).unwrap_err();
    assert_eq!(unretired_err.category(), "conflicting_state");
    assert_eq!(std::fs::read_link(&target).unwrap(), legacy);
    std::fs::remove_file(&legacy).unwrap();

    // 5. Target was already migrated concurrently to the desired source -> AlreadyCorrect.
    let converged_plan = discover_migrate();
    std::fs::remove_file(&target).unwrap();
    std::os::unix::fs::symlink(&source, &target).unwrap();
    assert_eq!(
        resource.apply_plan(converged_plan).unwrap(),
        ResourceChange::AlreadyCorrect
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), source);

    // 6. Source was retargeted outside the symlinks directory after discovery.
    let escaped_source_plan = discover_migrate();
    std::fs::remove_file(&source).unwrap();
    std::os::unix::fs::symlink(outside.join("other"), &source).unwrap();
    let escaped_err = resource.apply_plan(escaped_source_plan).unwrap_err();
    assert_eq!(escaped_err.category(), "conflicting_state");
    assert!(
        format!("{escaped_err:#}").contains("outside its symlinks directory"),
        "{escaped_err:#}"
    );
    assert_eq!(std::fs::read_link(&target).unwrap(), legacy);
}

#[test]
fn process_planned_resources_installs_migrates_and_preserves_conflicts() {
    use crate::engine::{ProcessOpts, process_planned_resources};
    use crate::test_helpers::{ContextBuilder, task_batch};

    let fixture = tempfile::tempdir_in(".").unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let sources = root.join("symlinks");
    let home = root.join("home");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::create_dir_all(&home).unwrap();

    let src_create = sources.join("create");
    let src_migrate = sources.join("migrate");
    let src_ok = sources.join("ok");
    let src_conflict = sources.join("conflict");
    for path in [&src_create, &src_migrate, &src_ok, &src_conflict] {
        std::fs::write(path, "managed").unwrap();
    }

    let tgt_create = home.join(".create");
    let tgt_migrate = home.join(".migrate");
    let tgt_ok = home.join(".ok");
    let tgt_conflict = home.join(".conflict");
    let legacy = sources.join("retired");
    std::os::unix::fs::symlink(&legacy, &tgt_migrate).unwrap();
    std::os::unix::fs::symlink(&src_ok, &tgt_ok).unwrap();
    std::fs::write(&tgt_conflict, "keep user file").unwrap();

    let exec: Arc<dyn Executor> = Arc::new(crate::infra::exec::MockExecutor::new());
    let resources = || {
        vec![
            SymlinkResource::new(&src_create, &tgt_create, Arc::clone(&exec))
                .with_source_directory(sources.clone())
                .with_display_roots(&home, &root),
            SymlinkResource::new(&src_migrate, &tgt_migrate, Arc::clone(&exec))
                .with_source_directory(sources.clone())
                .with_legacy_source(Some(legacy.clone()))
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

    // Dry-run plans Create + MigrateLegacy without touching the filesystem.
    let dry = process_planned_resources(
        &ctx.with_dry_run(true),
        resources(),
        &ProcessOpts::strict("link"),
    )
    .unwrap();
    let dry_stats = task_batch(&dry);
    assert_eq!(dry_stats.changed_count(), 2);
    assert_eq!(dry_stats.already_ok_count(), 1);
    assert_eq!(dry_stats.failed_count(), 1);
    assert!(tgt_create.symlink_metadata().is_err());
    assert_eq!(std::fs::read_link(&tgt_migrate).unwrap(), legacy);

    // Real run applies Create + MigrateLegacy, leaves ok alone, and preserves conflict.
    let real = process_planned_resources(&ctx, resources(), &ProcessOpts::strict("link")).unwrap();
    let real_stats = task_batch(&real);
    assert_eq!(real_stats.changed_count(), 2);
    assert_eq!(real_stats.already_ok_count(), 1);
    assert_eq!(real_stats.failed_count(), 1);
    assert_eq!(std::fs::read_link(&tgt_create).unwrap(), src_create);
    assert_eq!(std::fs::read_link(&tgt_migrate).unwrap(), src_migrate);
    assert_eq!(std::fs::read_link(&tgt_ok).unwrap(), src_ok);
    assert_eq!(
        std::fs::read_to_string(&tgt_conflict).unwrap(),
        "keep user file"
    );
}
