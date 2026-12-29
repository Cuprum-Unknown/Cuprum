use super::*;

fn entry(name: &str, version: &str, dependencies: &[&str]) -> ProfileEntry {
    ProfileEntry {
        mod_id: name.into(),
        version: version.into(),
        source: Some(format!("thunderstore:Test-{name}")),
        enabled: true,
        dependencies: dependencies.iter().map(|value| (*value).into()).collect(),
        ..Default::default()
    }
}

#[test]
fn reports_joint_upgrade_and_reverse_dependencies_without_mutating_profiles() {
    let before = Profile {
        name: "Default".into(),
        entries: vec![
            entry("A", "1.0.0", &["Test-B-1.0.0"]),
            entry("B", "1.0.0", &[]),
        ],
        ..Default::default()
    };
    let mut target = before.clone();
    target.entries[1].version = "2.0.0".into();
    let blocked = TransactionPlan::between(&before, &target).unwrap();
    assert!(blocked.dependencies.iter().any(|edge| matches!(
        &edge.state,
        DependencyState::VersionMismatch { provider, .. } if provider == "B"
    )));
    target.entries[0] = entry("A", "2.0.0", &["Test-B-2.0.0", "Test-C-1.0.0"]);
    target.entries.push(entry("C", "1.0.0", &[]));
    let plan = TransactionPlan::between(&before, &target).unwrap();
    assert_eq!(
        plan.changes
            .iter()
            .map(|change| change.action)
            .collect::<Vec<_>>(),
        [
            PackageAction::Upgrade,
            PackageAction::Upgrade,
            PackageAction::Install
        ]
    );
    assert_eq!(
        plan.dependencies
            .iter()
            .filter(|edge| edge.dependent == "A")
            .count(),
        2
    );
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::Matched { .. }))
    );
    assert_eq!(before.entries[1].version, "1.0.0");
}

#[test]
fn does_not_assume_external_provider_or_compare_cross_source_versions() {
    let before = Profile {
        name: "Default".into(),
        entries: vec![entry("A", "1.0.0", &["Test-B-1.0.0"])],
        ..Default::default()
    };
    let plan = TransactionPlan::between(&before, &before).unwrap();
    assert_eq!(
        plan.dependencies[0].state,
        DependencyState::NoManagedProvider
    );
    let mut after = before.clone();
    after.entries[0].source = Some("nexus:42".into());
    after.entries[0].version = "9.0.0".into();
    assert_eq!(
        TransactionPlan::between(&before, &after).unwrap().changes[0].action,
        PackageAction::Replace
    );
    after.entries.push(after.entries[0].clone());
    assert!(TransactionPlan::between(&before, &after).is_err());
}
