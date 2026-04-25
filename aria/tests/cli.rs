//! CLI integration tests — exercises the `aria` binary's exit codes and stderr.
//!
//! Uses CARGO_BIN_EXE_aria (set by Cargo test harness) to invoke the real binary.
//! Covers: no-args usage, nonexistent file, parse error exit code, run without main.

use std::path::PathBuf;
use std::process::Command;

fn project_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn aria_bin() -> String {
    env!("CARGO_BIN_EXE_aria").to_string()
}

/// Write a temporary Aria source file and return its path.
fn tmp_aria(name: &str, content: &str) -> PathBuf {
    let dir = std::env::temp_dir();
    let path = dir.join(name);
    std::fs::write(&path, content).expect("write tmp file");
    path
}

// ─── aria (no args) ────────────────────────────────────────

#[test]
fn no_args_prints_usage_and_exits_2() {
    let out = Command::new(aria_bin()).output().unwrap();
    // Must exit with code 2 (usage error).
    assert_eq!(out.status.code(), Some(2), "expected exit 2 with no args");
    // Usage text must appear on stderr.
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("aria"), "expected 'aria' in usage, got: {stderr}");
}

// ─── aria --help ────────────────────────────────────────────

#[test]
fn help_flag_exits_0() {
    let out = Command::new(aria_bin()).arg("--help").output().unwrap();
    assert!(out.status.success(), "expected exit 0 for --help, got {:?}", out.status);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("aria"), "expected usage text on stderr");
}

// ─── aria parse <file> ──────────────────────────────────────

#[test]
fn parse_valid_file_exits_0() {
    let path = project_dir().join("examples/runnable/01_hello.aria");
    let out = Command::new(aria_bin()).args(["parse", path.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(),
        "expected exit 0 for valid parse, stderr: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn parse_invalid_file_exits_1_with_stderr_diagnostic() {
    let path = tmp_aria("aria_cli_test_bad_parse.aria", "fn (");
    let out = Command::new(aria_bin()).args(["parse", path.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "expected exit 1 for parse error");
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Must emit a diagnostic message (not silent).
    assert!(!stderr.is_empty(), "expected non-empty stderr on parse failure");
}

#[test]
fn parse_nonexistent_file_exits_1() {
    let out = Command::new(aria_bin())
        .args(["parse", "/nonexistent/path/does_not_exist_aria_test.aria"])
        .output().unwrap();
    assert_eq!(out.status.code(), Some(1), "expected exit 1 for missing file");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.is_empty(), "expected an error message on stderr");
}

// ─── aria run <file> ────────────────────────────────────────

#[test]
fn run_file_with_no_main_exits_1_with_diagnostic() {
    let path = tmp_aria("aria_cli_test_no_main.aria", "fn helper() -> Int = 42");
    let out = Command::new(aria_bin()).args(["run", path.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "expected exit 1 when main is absent");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("main"), "expected 'main' mention in stderr, got: {stderr}");
}

#[test]
fn run_nonexistent_file_exits_1() {
    let out = Command::new(aria_bin())
        .args(["run", "/nonexistent/path/does_not_exist_aria_test.aria"])
        .output().unwrap();
    assert_eq!(out.status.code(), Some(1), "expected exit 1 for missing file");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.is_empty(), "expected error text on stderr");
}

// ─── aria check <file> ──────────────────────────────────────

#[test]
fn check_valid_file_exits_0() {
    let path = project_dir().join("examples/runnable/01_hello.aria");
    let out = Command::new(aria_bin()).args(["check", path.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(),
        "expected exit 0 for valid check, stderr: {}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn check_type_error_file_exits_1() {
    // A clear type error: Bool && Int
    let path = tmp_aria("aria_cli_test_type_err.aria",
        "fn x() -> Bool = true && 1\nfn main() {}");
    let out = Command::new(aria_bin()).args(["check", path.to_str().unwrap()]).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "expected exit 1 for type error");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.is_empty(), "expected diagnostic on stderr");
}
