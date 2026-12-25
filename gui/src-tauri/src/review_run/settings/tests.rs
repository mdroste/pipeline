use super::{freeze_for_run, load};
use crate::review_run::ReviewRun as _;
use crate::settings::Settings;

#[test]
fn frozen_settings_remain_scoped_across_spawned_work() {
    let first = crate::run_scope::ActiveScope::begin("settings-frozen-first");
    let second = crate::run_scope::ActiveScope::begin("settings-frozen-second");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(crate::run_scope::scoped(first.scope().clone(), async {
        let first_guard = freeze_for_run(Settings {
            max_workers: 1,
            ..Default::default()
        });
        assert_eq!(load().max_workers, 1);
        assert_eq!(
            crate::run_scope::spawn(async { load().max_workers })
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            crate::run_scope::spawn_blocking(|| load().max_workers)
                .await
                .unwrap(),
            1
        );
        crate::run_scope::scoped(second.scope().clone(), async {
            let second_guard = freeze_for_run(Settings {
                max_workers: 2,
                ..Default::default()
            });
            assert_eq!(load().max_workers, 2);
            assert_eq!(first.scope().frozen_settings().unwrap().max_workers, 1);
            drop(second_guard);
            assert!(second.scope().frozen_settings().is_none());
        })
        .await;
        assert_eq!(load().max_workers, 1);
        drop(first_guard);
        assert!(first.scope().frozen_settings().is_none());
    }));
}

#[test]
fn stale_frozen_guard_does_not_release_replacement() {
    let run = crate::run_scope::ActiveScope::begin("settings-frozen-replacement");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(crate::run_scope::scoped(run.scope().clone(), async {
        let old_guard = freeze_for_run(Settings {
            max_workers: 1,
            ..Default::default()
        });
        let current_guard = freeze_for_run(Settings {
            max_workers: 2,
            ..Default::default()
        });
        drop(old_guard);
        assert_eq!(load().max_workers, 2);
        drop(current_guard);
        assert!(run.scope().frozen_settings().is_none());
    }));
}
