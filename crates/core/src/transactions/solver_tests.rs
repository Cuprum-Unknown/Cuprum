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
        is_deprecated: false,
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

#[test]
fn interactive_retry_requires_an_enabled_provider_and_prefers_a_strict_solution() {
    let mut profile = base();
    let root = pkg("Addon", &[("1.0.0", &["Test-B-0.9.0"])]);
    let preview = |profile: &Profile, catalogue: &[Package]| {
        solver::preview(universe(
            profile,
            catalogue,
            vec![exact("Test-Addon-1.0.0")],
            vec![],
        ))
    };
    assert!(
        preview(&profile, std::slice::from_ref(&root))
            .unwrap()
            .can_force_install()
    );
    profile.entries.remove(0);
    profile.entries[0].enabled = false;
    assert!(preview(&profile, std::slice::from_ref(&root)).is_err());
    profile.entries.clear();
    assert!(preview(&profile, &[root]).is_err());
    let mut packages = catalogue();
    packages.push(pkg("Addon", &[("1.0.0", &["Test-B-2.0.0"])]));
    let plan = preview(&base(), &packages).unwrap();
    assert!(!plan.can_force_install());
    assert!(
        plan.dependencies
            .iter()
            .all(|edge| matches!(edge.state, DependencyState::Matched { .. }))
    );
}

#[test]
fn consent_follows_only_the_direct_requirement_and_provider_version() {
    let preview = |before: &Profile, name: &str, version: &str, dependencies: &[&str]| {
        solver::preview(universe(
            before,
            &[pkg(name, &[(version, dependencies)])],
            vec![exact(&format!("Test-{name}-{version}"))],
            vec![],
        ))
        .unwrap()
    };
    let mut initial = Profile::new("Default");
    let mut provider = installed("C", "2.0.0", &[]);
    provider.automatic = true;
    initial.entries.push(provider);
    let install = preview(&initial, "B", "1.0.0", &["Test-C-1.0.0"]);
    assert_eq!(install.pending_mismatches().count(), 1);
    assert!(initial.accepted_mismatches.is_empty());
    let accepted = install.after;
    assert!(accepted.orphaned_dependencies().is_empty());
    let upstream = preview(&accepted, "A", "1.0.0", &["Test-B-1.0.0"]);
    assert_eq!(upstream.pending_mismatches().count(), 0);
    let same = preview(&accepted, "B", "1.1.0", &["Test-C-1.0.0"]);
    assert_eq!(same.pending_mismatches().count(), 0);
    assert_eq!(same.after.accepted_mismatches, accepted.accepted_mismatches);

    let extra = preview(&accepted, "D", "1.0.0", &["Test-C-1.0.0"]);
    assert_eq!(extra.pending_mismatches().count(), 1);
    assert_eq!(
        extra.pending_mismatches().next().unwrap().dependent,
        "thunderstore.test-d"
    );
    assert_eq!(extra.after.accepted_mismatches.len(), 2);
    let changed = preview(&accepted, "B", "1.1.0", &["Test-C-1.1.0"]);
    assert_eq!(changed.pending_mismatches().count(), 1);
    assert_eq!(changed.after.accepted_mismatches.len(), 1);
    assert_eq!(
        changed
            .after
            .accepted_mismatches
            .first()
            .unwrap()
            .requirement,
        "Test-C-1.1.0"
    );
    let upgrade = preview(&accepted, "C", "2.1.0", &[]);
    assert_eq!(upgrade.pending_mismatches().count(), 1);
    assert_eq!(upgrade.after.accepted_mismatches.len(), 1);
    assert_eq!(
        upgrade.after.accepted_mismatches.first().unwrap().installed,
        "2.1.0"
    );

    let resolved = preview(&accepted, "B", "1.1.0", &["Test-C-2.0.0"]);
    assert!(resolved.after.accepted_mismatches.is_empty());
    let again = preview(&resolved.after, "B", "1.2.0", &["Test-C-1.0.0"]);
    assert_eq!(again.pending_mismatches().count(), 1);

    let mut disabled = accepted.clone();
    disabled
        .entries
        .iter_mut()
        .for_each(|entry| entry.enabled = false);
    disabled.prune_mismatches();
    assert_eq!(disabled.accepted_mismatches, accepted.accepted_mismatches);
    disabled
        .entries
        .retain(|e| e.source.as_deref() != Some("thunderstore:Test-C"));
    disabled.prune_mismatches();
    assert!(disabled.accepted_mismatches.is_empty());
}

#[test]
fn accepted_mismatch_does_not_block_unrelated_joint_upgrade_or_mask_real_conflict() {
    let mut initial = Profile::new("Default");
    initial.entries.push(installed("CUCoreLib", "1.2.1", &[]));
    initial.entries.push(installed("OtherLib", "1.0.0", &[]));
    let accepted = solver::preview(universe(
        &initial,
        &[pkg("Prosthetics", &[("1.1.9", &["Test-CUCoreLib-1.1.0"])])],
        vec![exact("Test-Prosthetics-1.1.9")],
        vec![],
    ))
    .unwrap()
    .after;
    assert_eq!(accepted.accepted_mismatches.len(), 1);

    let upgrade_plan = solver::preview(universe(
        &accepted,
        &[
            pkg("OtherLib", &[("2.0.0", &[])]),
            pkg("NewMod", &[("1.0.0", &["Test-OtherLib-2.0.0"])]),
        ],
        vec![exact("Test-NewMod-1.0.0")],
        vec![],
    ))
    .unwrap();
    assert_eq!(upgrade_plan.pending_mismatches().count(), 0);
    assert_eq!(
        upgrade_plan.after.accepted_mismatches,
        accepted.accepted_mismatches
    );
    assert!(upgrade_plan.changes.iter().any(|change| {
        change.action == PackageAction::Upgrade
            && change
                .after
                .as_ref()
                .is_some_and(|e| e.mod_id == "thunderstore.test-otherlib" && e.version == "2.0.0")
    }));

    let err = solver::preview(universe(
        &accepted,
        &[pkg("Broken", &[("1.0.0", &["Test-Missing-1.0.0"])])],
        vec![exact("Test-Broken-1.0.0")],
        vec![],
    ))
    .unwrap_err();
    let SolveError::Conflict(report) = err else {
        panic!("expected conflict");
    };
    assert!(report.requirements.iter().any(|edge| {
        edge.missing
            && edge.needs.matches("test-missing", "1.0.0")
            && edge
                .from
                .as_ref()
                .is_some_and(|pkg| pkg.id == "thunderstore.test-broken")
    }));
    assert!(!report.requirements.iter().any(|edge| {
        edge.from
            .as_ref()
            .is_some_and(|pkg| pkg.id == "thunderstore.test-prosthetics")
    }));
}

#[test]
fn cur_bepinex_edge_is_external_verified_with_accepted_and_new_mismatches() {
    let recipe_bytes = serde_json::to_vec(&serde_json::json!({
        "schema_version": 3,
        "package": {
            "id": "cur:zxq2001/grayplanets-delight",
            "version": "2.2.0",
            "revision": 1,
            "kind": "mod",
            "name": "Grayplanet's Delight",
            "upstream": "https://github.com/zxq2001/GrayplanetsDelight",
            "license": "LicenseRef-MITNC-1.1"
        },
        "relations": {
            "depends": [
                "bepinex>=5.0.0,<6.0.0",
                "thunderstore:Test-CUCoreLib>=1.2.0"
            ]
        },
        "sources": [{
            "id": "release",
            "kind": "file",
            "filename": "GrayplanetsDelight.dll",
            "origin": {
                "type": "https",
                "url": "https://github.com/zxq2001/GrayplanetsDelight/releases/download/v2.2.0/GrayplanetsDelight.dll"
            },
            "sha256": "a".repeat(64)
        }],
        "install": [{
            "from": "release",
            "target": "plugins"
        }]
    }))
    .unwrap();
    let recipe = crate::cur::Recipe::parse_json(&recipe_bytes).unwrap();
    let request = exact("cur:zxq2001/grayplanets-delight@2.2.0");

    let mut unconfirmed = Profile::new("Default");
    unconfirmed
        .entries
        .push(installed("CUCoreLib", "1.2.1", &[]));
    unconfirmed
        .entries
        .push(installed("Prosthetics", "1.1.9", &["Test-CUCoreLib-1.1.0"]));

    // Case 1: unconfirmed mismatch in profile — retry succeeds because bepinex edge is ExternalVerified.
    let retry_plan = solver::preview(
        CandidateUniverse::build_cur(
            &unconfirmed,
            std::slice::from_ref(&recipe),
            &[],
            request.clone(),
            vec![],
            Some([5, 4, 23]),
            &PackageIdentities::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(retry_plan.pending_mismatches().count(), 1);
    assert!(retry_plan.dependencies.iter().any(|edge| {
        edge.requirement == "bepinex>=5.0.0,<6.0.0"
            && edge.state
                == DependencyState::ExternalVerified {
                    evidence: "bepinex@5.4.23".into(),
                }
    }));

    // Case 2: already-accepted mismatch in profile — strict solve succeeds directly with 0 pending mismatches.
    let mut accepted = unconfirmed;
    accepted
        .accepted_mismatches
        .insert(crate::profiles::DependencyException {
            dependent: "thunderstore:Test-Prosthetics".into(),
            requirement: "Test-CUCoreLib-1.1.0".into(),
            provider: "thunderstore:Test-CUCoreLib".into(),
            installed: "1.2.1".into(),
        });
    let plan = solver::preview(
        CandidateUniverse::build_cur(
            &accepted,
            &[recipe],
            &[],
            request,
            vec![],
            Some([5, 4, 23]),
            &PackageIdentities::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(plan.pending_mismatches().count(), 0);
    assert_eq!(plan.after.accepted_mismatches, accepted.accepted_mismatches);
    assert!(plan.dependencies.iter().any(|edge| {
        edge.requirement == "bepinex>=5.0.0,<6.0.0"
            && edge.state
                == DependencyState::ExternalVerified {
                    evidence: "bepinex@5.4.23".into(),
                }
    }));
}

#[test]
fn accepted_cur_mismatch_resolves_when_provider_is_explicitly_upgraded() {
    let mut profile = Profile::new("Default");
    profile.entries.push(ProfileEntry {
        mod_id: "cur.test.lib".into(),
        version: "2.0.0".into(),
        source: Some("cur:test/lib".into()),
        cur: Some(Default::default()),
        ..Default::default()
    });
    profile.entries.push(ProfileEntry {
        mod_id: "cur.test.addon".into(),
        version: "1.0.0".into(),
        source: Some("cur:test/addon".into()),
        dependencies: vec!["cur:test/lib>=2.1.0".into()],
        cur: Some(Default::default()),
        ..Default::default()
    });
    profile
        .accepted_mismatches
        .insert(crate::profiles::DependencyException {
            dependent: "cur:test/addon".into(),
            requirement: "cur:test/lib>=2.1.0".into(),
            provider: "cur:test/lib".into(),
            installed: "2.0.0".into(),
        });
    let lib_v21 = crate::cur::Recipe::parse_json(
        &serde_json::to_vec(&serde_json::json!({
            "schema_version": 3,
            "package": {
                "id": "cur:test/lib",
                "version": "2.1.0",
                "revision": 1,
                "kind": "mod",
                "name": "Lib",
                "upstream": "https://github.com/test/lib",
                "license": "MIT"
            },
            "sources": [{
                "id": "release",
                "kind": "file",
                "filename": "Lib.dll",
                "origin": {
                    "type": "https",
                    "url": "https://github.com/test/lib/releases/download/v2.1.0/Lib.dll"
                },
                "sha256": "b".repeat(64)
            }],
            "install": [{
                "from": "release",
                "target": "plugins"
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let plan = solver::preview(
        CandidateUniverse::build_cur(
            &profile,
            &[lib_v21],
            &[],
            exact("cur:test/lib@2.1.0"),
            vec![],
            None,
            &PackageIdentities::default(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(plan.pending_mismatches().count(), 0);
    assert!(plan.after.accepted_mismatches.is_empty());
}
