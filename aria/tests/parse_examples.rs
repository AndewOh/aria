//! Integration test: 모든 examples/*.aria 가 파싱 성공해야 함.
//!
//! 의미 검증(타입/효과/메모리 모드)은 이 단계에서 X. 파싱만.

use std::fs;
use std::path::PathBuf;

fn examples_dir() -> PathBuf {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    crate_dir.parent().expect("crate parent").join("examples")
}

fn parse_file(path: &std::path::Path) -> Result<aria::ast::Module, String> {
    let src = fs::read_to_string(path)
        .map_err(|e| format!("read {path:?}: {e}"))?;
    aria::parser::parse(&src).map_err(|e| format!("parse {path:?}: {e}"))
}

#[test]
fn all_examples_parse() {
    let dir = examples_dir();
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("read_dir {dir:?}: {e}"))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map_or(false, |x| x == "aria"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no examples found in {dir:?}");

    let mut failures = Vec::new();
    for p in &paths {
        match parse_file(p) {
            Ok(m) => {
                eprintln!("OK   {} — {} items", p.file_name().unwrap().to_string_lossy(), m.items.len());
            }
            Err(e) => {
                eprintln!("FAIL {} — {e}", p.file_name().unwrap().to_string_lossy());
                failures.push(p.clone());
            }
        }
    }
    assert!(failures.is_empty(), "{} example(s) failed to parse: {:?}", failures.len(), failures);
}
