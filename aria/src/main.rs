//! `aria` CLI — Phase B-5 (0.1).
//!
//! 사용법:
//!   aria run <file.aria>     — 파싱·타입검사·실행 (main 호출, stdout 출력)
//!   aria parse <file.aria>   — 파싱만 (성공 시 침묵, 실패 시 진단)
//!   aria check <file.aria>   — 파싱 + 약식 타입 검사
//!   aria --help              — 도움말

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::from(2);
    }
    match args[1].as_str() {
        "--help" | "-h" => { print_usage(); ExitCode::SUCCESS }
        "run"   if args.len() == 3 => cmd_run(&PathBuf::from(&args[2])),
        "parse" if args.len() == 3 => cmd_parse(&PathBuf::from(&args[2])),
        "check" if args.len() == 3 => cmd_check(&PathBuf::from(&args[2])),
        _ => { print_usage(); ExitCode::from(2) }
    }
}

fn print_usage() {
    eprintln!("aria 0.1 — usage:");
    eprintln!("  aria run   <file.aria>   — parse, type-check, execute main()");
    eprintln!("  aria parse <file.aria>   — parse only");
    eprintln!("  aria check <file.aria>   — parse + lightweight type check");
}

fn read(path: &PathBuf) -> Result<String, ExitCode> {
    std::fs::read_to_string(path).map_err(|e| {
        eprintln!("aria: cannot read {}: {e}", path.display());
        ExitCode::from(1)
    })
}

fn cmd_parse(path: &PathBuf) -> ExitCode {
    let Ok(src) = read(path) else { return ExitCode::from(1); };
    match aria::parser::parse(&src) {
        Ok(_) => ExitCode::SUCCESS,
        Err(d) => { eprintln!("{}: {}", path.display(), d); ExitCode::from(1) }
    }
}

fn cmd_check(path: &PathBuf) -> ExitCode {
    let Ok(src) = read(path) else { return ExitCode::from(1); };
    let m = match aria::parser::parse(&src) {
        Ok(m) => m,
        Err(d) => { eprintln!("{}: {}", path.display(), d); return ExitCode::from(1); }
    };
    match aria::typer::check(&m) {
        Ok(_) => ExitCode::SUCCESS,
        Err(d) => { eprintln!("{}: {}", path.display(), d); ExitCode::from(1) }
    }
}

fn cmd_run(path: &PathBuf) -> ExitCode {
    let Ok(src) = read(path) else { return ExitCode::from(1); };
    let m = match aria::parser::parse(&src) {
        Ok(m) => m,
        Err(d) => { eprintln!("{}: {}", path.display(), d); return ExitCode::from(1); }
    };
    let st = match aria::typer::check(&m) {
        Ok(s) => s,
        Err(d) => { eprintln!("{}: {}", path.display(), d); return ExitCode::from(1); }
    };
    match aria::eval::run(&m, st) {
        Ok(_v) => ExitCode::SUCCESS,
        Err(d) => { eprintln!("{}: {}", path.display(), d); ExitCode::from(1) }
    }
}
