#[test]
fn test_project_compiles() {
    let output = std::process::Command::new("cargo")
        .arg("check")
        .output()
        .expect("Failed to run cargo check");

    assert!(output.status.success(), "Project should compile without errors");
}

#[test]
fn test_project_builds() {
    let output = std::process::Command::new("cargo")
        .arg("build")
        .output()
        .expect("Failed to run cargo build");

    assert!(output.status.success(), "Project should build successfully");
}
