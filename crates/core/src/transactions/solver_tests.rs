use super::{
    solver::{ConflictCause, SolveError, solve, solve_with_cancel},
    universe::{CandidateUniverse, ExactRequirement, VerifiedProvider},
    *,
};
use crate::{
    catalogs::PackageIdentities,
    thunderstore::{Package, Version},
};

fn pkg(name: &str, releases: &[(&str, &[&str])]) -> Package {
    Package {
        name: name.into(),
        full_name: format!("Test-{name}"),
        owner: "Test".into(),
        has_nsfw_content: false,
        versions: releases
            .iter()
            .map(|(version, deps)| Version {
                version_number: (*version).into(),
                description: String::new(),
                icon: None,
                dependencies: deps.iter().map(|d| (*d).into()).collect(),
                download_url: String::new(),
                file_size: 1,
            })
            .collect(),
    }
}
fn installed(name: &str, version: &str, deps: &[&str]) -> ProfileEntry {
    ProfileEntry {
        mod_id: format!("thunderstore.test-{}", name.to_lowercase()),
        version: version.into(),
        source: Some(format!("thunderstore:Test-{name}")),
        enabled: true,
        dependencies: deps.iter().map(|v| (*v).into()).collect(),
        ..Default::default()
    }
}
fn exact(s: &str) -> ExactRequirement {
    ExactRequirement::parse(s).unwrap()
}
fn base() -> Profile {
    Profile {
        name: "Default".into(),
        entries: vec![
            installed("A", "1.0.0", &["Test-B-1.0.0"]),
            installed("B", "1.0.0", &[]),
        ],
        ..Default::default()
    }
}
fn catalogue() -> Vec<Package> {
    vec![
        pkg("A", &[("2.0.0", &["Test-B-2.0.0", "Test-C-1.0.0"])]),
        pkg("B", &[("2.0.0", &[])]),
        pkg("C", &[("1.0.0", &[])]),
    ]
}
fn universe(
    p: &Profile,
    c: &[Package],
    requests: Vec<ExactRequirement>,
    external: Vec<VerifiedProvider>,
) -> CandidateUniverse {
    CandidateUniverse::build(p, c, requests, external, &PackageIdentities::default()).unwrap()
}

#[test]
fn resolvo_joint_upgrade_preserves_all_packages_and_favors_installed() {
    let p = base();
    let c = catalogue();
    let keep = solve(&universe(&p, &c, vec![], vec![])).unwrap();
    assert!(
        keep.changes
            .iter()
            .all(|change| change.action == PackageAction::Keep)
    );
    let u = universe(&p, &c, vec![exact("Test-B-2.0.0")], vec![]);
    let plan = solve(&u).unwrap();
    assert_eq!(
        plan.changes.iter().map(|c| c.action).collect::<Vec<_>>(),
        [
            PackageAction::Upgrade,
            PackageAction::Upgrade,
            PackageAction::Install
        ]
    );
    assert_eq!(plan, solve(&u).unwrap());
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::Matched { .. }))
    );
    assert_eq!(p.entries[1].version, "1.0.0");
}
#[test]
fn resolvo_unsat_does_not_remove_or_downgrade() {
    let p = base();
    let c = vec![pkg("B", &[("2.0.0", &[]), ("0.9.0", &[])])];
    assert!(solve(&universe(&p, &c, vec![exact("Test-B-2.0.0")], vec![])).is_err());
    assert!(solve(&universe(&p, &c, vec![exact("Test-B-0.9.0")], vec![])).is_err());
}
#[test]
fn resolvo_external_provider_is_not_an_install_or_implicit_source_switch() {
    let p = Profile::default();
    let c = vec![
        pkg("A", &[("1.0.0", &["Test-B-1.0.0"])]),
        pkg("B", &[("1.0.0", &[])]),
    ];
    let ext = VerifiedProvider {
        requirement: exact("Test-B-1.0.0"),
        evidence: "verified test DLL".into(),
    };
    let plan = solve(&universe(
        &p,
        &c,
        vec![exact("Test-A-1.0.0")],
        vec![ext.clone()],
    ))
    .unwrap();
    assert_eq!(plan.after.entries.len(), 1);
    assert!(matches!(
        plan.dependencies[0].state,
        DependencyState::ExternalVerified { .. }
    ));
    assert!(solve(&universe(&p, &c, vec![exact("Test-B-1.0.0")], vec![ext])).is_err());
}
#[test]
fn resolvo_disabled_provider_is_not_reenabled() {
    let mut p = base();
    p.entries[1].enabled = false;
    assert!(
        solve(&universe(
            &p,
            &catalogue(),
            vec![exact("Test-B-2.0.0")],
            vec![]
        ))
        .is_err()
    );
}
#[test]
fn resolvo_cancelled() {
    let u = universe(&base(), &catalogue(), vec![exact("Test-B-2.0.0")], vec![]);
    let flag = std::sync::atomic::AtomicBool::new(true);
    assert_eq!(
        solve_with_cancel(&u, Some(&flag)),
        Err(SolveError::Cancelled)
    );
}

#[test]
fn reports_both_versions_and_the_indirect_chain_that_requires_them() {
    let packages = [
        pkg("B", &[("2.0.0", &[])]),
        pkg("C", &[("1.0.0", &["Test-D-1.0.0"])]),
        pkg("D", &[("1.0.0", &["Test-B-2.0.0"])]),
    ];
    let error = solve(&universe(
        &base(),
        &packages,
        vec![exact("Test-C-1.0.0")],
        vec![],
    ))
    .unwrap_err();
    let SolveError::Conflict(report) = error else {
        panic!("expected structured conflict");
    };
    for (from, dependency, version) in [
        ("a", "b", "1.0.0"),
        ("c", "d", "1.0.0"),
        ("d", "b", "2.0.0"),
    ] {
        assert!(report.requirements.iter().any(|edge| {
            edge.from
                .as_ref()
                .is_some_and(|package| package.id == format!("thunderstore.test-{from}"))
                && edge.needs.matches(&format!("test-{dependency}"), version)
        }));
    }
    assert!(report.causes.iter().any(|cause| matches!(
        cause,
        ConflictCause::SamePackage(left, right)
            if left.id == "thunderstore.test-b" && right.id == left.id && left.version != right.version
    )));
}

#[test]
fn reports_the_missing_exact_dependency() {
    let packages = [pkg("A", &[("1.0.0", &["Test-B-2.0.0"])])];
    let error = solve(&universe(
        &Profile::default(),
        &packages,
        vec![exact("Test-A-1.0.0")],
        vec![],
    ))
    .unwrap_err();
    let SolveError::Conflict(report) = error else {
        panic!("expected structured conflict");
    };
    assert!(report.requirements.iter().any(|edge| {
        edge.missing
            && edge.needs.matches("test-b", "2.0.0")
            && edge
                .from
                .as_ref()
                .is_some_and(|package| package.id == "thunderstore.test-a")
    }));
}

#[test]
fn resolvo_conflicting_identites_and_exact_pins_are_hard_constraints() {
    let p = Profile::default();
    let c = vec![
        pkg("A", &[("1.0.0", &[]), ("2.0.0", &[])]),
        pkg("B", &[("1.0.0", &[])]),
    ];
    let identities=PackageIdentities::parse(r#"{"packages":[
        {"id":"Test-A","aliases":[],"guid":"test.a","dll":"A.dll","provides":[],"conflicts":["Test-B"],"replaces":[]},
        {"id":"Test-B","aliases":[],"guid":"test.b","dll":"B.dll","provides":[],"conflicts":[],"replaces":[]}
    ]}"#).unwrap();
    let build = |req| CandidateUniverse::build(&p, &c, req, vec![], &identities).unwrap();
    assert!(solve(&build(vec![exact("Test-A-1.0.0"), exact("Test-B-1.0.0")])).is_err());
    assert!(solve(&build(vec![exact("Test-A-1.0.0"), exact("Test-A-2.0.0")])).is_err());
    assert_eq!(
        solve(&build(vec![exact("Test-A-1.0.0")]))
            .unwrap()
            .after
            .entries[0]
            .version,
        "1.0.0"
    );
}
