//! Running a JavaScript program under `node` from a test (the scripts the app sends to the page are
//! tested against fake elements, as in `components/modal/tests.rs`). `node` must be on the PATH: when
//! it is not, the test is skipped unless `PTV_REQUIRE_NODE` is set (CI sets it, so a missing `node`
//! there is a failure, not a silent skip).

use std::io::Write;

fn node_available() -> bool {
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Runs `program` under `node` and returns what it printed to stdout, or `None` when the test is to
/// be skipped (no `node`, and `PTV_REQUIRE_NODE` not set).
pub(crate) fn run_node(program: &str) -> Option<String> {
    if !node_available() {
        assert!(
            std::env::var_os("PTV_REQUIRE_NODE").is_none(),
            "PTV_REQUIRE_NODE is set but `node` is not on the PATH"
        );
        eprintln!(
            "skipped: `node` is not on the PATH (set PTV_REQUIRE_NODE=1 to make this a failure)"
        );
        return None;
    }
    let mut child = std::process::Command::new("node")
        .arg("-")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn node");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(program.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Some(String::from_utf8(output.stdout).unwrap())
}
