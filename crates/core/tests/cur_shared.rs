use cuprum_core::cur::Index;

#[test]
fn cross_language_index_cases() {
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/cur/index-cases.json")).unwrap();
    for case in cases.as_array().unwrap() {
        let bytes = serde_json::to_vec(&case["index"]).unwrap();
        assert_eq!(
            Index::parse(&bytes).is_ok(),
            case["valid"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn reads_index_generated_by_python_entry_tool() {
    let index = Index::parse(include_bytes!("fixtures/cur/generated-index.json")).unwrap();
    let release = index.available().next().unwrap();
    assert_eq!(release.package.id, "cur:alice/inventory-fix");
    assert_eq!(
        release.package.dependencies,
        ["cur:alice/shared-library>=1.2.0,<2.0.0", "cuprum>=0.1.0"]
    );
    assert!(
        release
            .package
            .description
            .as_deref()
            .unwrap()
            .contains("# Inventory Fix")
    );
}
