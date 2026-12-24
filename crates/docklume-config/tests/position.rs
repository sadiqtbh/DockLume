use docklume_config::{Config, DockPosition, ICON_SIZE_RANGE};

#[test]
fn every_edge_round_trips_pointer_coordinates() {
    for edge in [
        DockPosition::Bottom,
        DockPosition::Top,
        DockPosition::Left,
        DockPosition::Right,
    ] {
        for (x, y) in [(0.0, 0.0), (500.0, 66.0), (-24.0, -75.0), (900.0, 135.0)] {
            let p = edge.point(x, y, 66.0);
            assert_eq!(edge.inverse(p.0, p.1, 66.0), (x, y));
        }
    }
}
#[test]
fn top_and_side_docks_grow_inward_and_hide_outward() {
    assert_eq!(
        DockPosition::Top.rect(20.0, -20.0, 80.0, 80.0, 66.0),
        (20.0, 6.0, 80.0, 80.0)
    );
    assert_eq!(
        DockPosition::Left.rect(20.0, -20.0, 80.0, 80.0, 66.0),
        (6.0, 20.0, 80.0, 80.0)
    );
    assert_eq!(DockPosition::Right.point(0.0, 100.0, 0.0), (100.0, 0.0));
    assert_eq!(DockPosition::Left.point(0.0, 100.0, 0.0), (-100.0, 0.0));
}
#[test]
fn configuration_rejects_unsupported_edges_and_clamps_sizes() {
    assert!(serde_json::from_str::<Config>(r#"{"position":"diagonal"}"#).is_err());
    let c=serde_json::from_str::<Config>(r#"{"position":"right","iconSize":9999,"magnifiedSize":0,"notificationSeconds":999,"aiUsage":true,"menuBar":true,"checkUpdates":true}"#).unwrap().sanitized();
    assert_eq!(c.position, DockPosition::Right);
    assert_eq!(c.icon_size, ICON_SIZE_RANGE.1);
    assert_eq!(c.magnified_size, ICON_SIZE_RANGE.1);
    assert_eq!(c.notification_seconds, 15);
    assert!(!c.ai_usage && !c.menu_bar && !c.check_updates);
}
#[test]
fn reduced_motion_disables_magnification_without_losing_size_preference() {
    let c = Config {
        reduced_motion: true,
        ..Config::default()
    };
    assert_eq!(c.max_scale(), 1.0);
    assert_eq!(c.magnified_size, 77);
}
#[test]
fn repeated_save_replaces_existing_config() {
    let dir = std::env::temp_dir().join(format!("docklume-repeated-save-{}", std::process::id()));
    let path = dir.join("config.json");
    let mut config = Config::default();
    docklume_config::save(&path, &config).unwrap();
    config.position = DockPosition::Left;
    docklume_config::save(&path, &config).unwrap();
    assert_eq!(docklume_config::load(&path).unwrap(), Some(config));
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn concurrent_updates_do_not_lose_changes() {
    let dir = std::env::temp_dir().join(format!("docklume-concurrency-{}", std::process::id()));
    let path = dir.join("config.json");
    let workers: Vec<_> = (0..4)
        .map(|i| {
            let path = path.clone();
            std::thread::spawn(move || {
                for n in 0..10 {
                    docklume_config::update(&path, |mut c| {
                        c.pinned.push(format!("{i}-{n}"));
                        c
                    })
                    .unwrap();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(
        docklume_config::load(&path).unwrap().unwrap().pinned.len(),
        40
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(path.with_extension("lock")).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
