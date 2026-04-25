//! 통합 테스트 — examples/runnable/*.aria 를 실제 실행하고 stdout 검증.
//!
//! 0.1 vertical slice 검증 (parse → type-check → eval → captured stdout).

use std::path::PathBuf;

fn project_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn run(name: &str) -> String {
    let path = project_dir().join("examples/runnable").join(name);
    let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let m = aria::parser::parse(&src).unwrap_or_else(|e| panic!("parse {path:?}: {e}"));
    let st = aria::typer::check(&m).unwrap_or_else(|e| panic!("type {path:?}: {e}"));
    let (_v, out) = aria::eval::run_capture(&m, st)
        .unwrap_or_else(|e| panic!("eval {path:?}: {e}"));
    out
}

#[test]
fn hello_runs() {
    let out = run("01_hello.aria");
    assert_eq!(out, "Hello, Aria\n");
}

#[test]
fn arith_runs() {
    let out = run("02_arith.aria");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, vec!["add(3, 4) =", "7", "5! =", "120"]);
}

#[test]
fn control_flow_runs() {
    let out = run("03_control.aria");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "sum 1..=10:");
    assert_eq!(lines[1], "55");
    assert_eq!(lines[2], "collatz steps from 100:");
    // Collatz from 100: 25 steps to reach 1
    assert_eq!(lines[3], "25");
}

/// CLI 바이너리 통합 테스트 — 빌드된 `aria run` 으로 hello 실행.
#[test]
fn cli_run_hello() {
    use std::process::Command;
    let bin = env!("CARGO_BIN_EXE_aria");
    let path = project_dir().join("examples/runnable/01_hello.aria");
    let out = Command::new(bin).args(["run", path.to_str().unwrap()]).output().unwrap();
    assert!(out.status.success(), "exit: {:?}, stderr: {}", out.status,
        String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Hello, Aria\n");
}

#[test]
fn cli_parse_all_main_examples() {
    use std::process::Command;
    let bin = env!("CARGO_BIN_EXE_aria");
    let dir = project_dir().join("examples");
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "aria"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    for p in paths {
        let out = Command::new(bin).args(["parse", p.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(),
            "parse failed for {}: {}", p.display(), String::from_utf8_lossy(&out.stderr));
    }
}
