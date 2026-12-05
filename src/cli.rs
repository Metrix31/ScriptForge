use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::backend::{self, BuildError, Target};
use crate::diagnostics::Diagnostic;
use crate::source::Source;
use crate::{check_source, interpreter};

const USAGE: &str = "\
ScriptForge compiler prototype

USAGE:
    sf check <file.sf>                              Parse and type-check a file
    sf run <file.sf>                                Check and run a file (prototype interpreter)
    sf build <file.sf> --target web [--out <dir>]   Generate index.html, style.css, script.js (default dir: dist)
    sf build <file.sf> --target native|bytecode     Not implemented yet
    sf --help | --version

Exit codes: 0 success, 1 compile, runtime or I/O error, 2 usage error or unsupported feature.";

/// Runs the CLI and returns the process exit code.
pub fn run(args: Vec<String>) -> i32 {
    match args.first().map(String::as_str) {
        None => {
            eprintln!("{USAGE}");
            2
        }
        Some("-h") | Some("--help") | Some("help") => {
            println!("{USAGE}");
            0
        }
        Some("-V") | Some("--version") | Some("version") => {
            println!("sf {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("check") => cmd_check(&args[1..]),
        Some("run") => cmd_run(&args[1..]),
        Some("build") => cmd_build(&args[1..]),
        Some(other) => {
            eprintln!("error: unknown command `{other}`\n\n{USAGE}");
            2
        }
    }
}

fn load(path: &str) -> Result<Source, i32> {
    if !path.ends_with(".sf") {
        eprintln!(
            "error: `{path}` is not a ScriptForge source file (expected the `.sf` extension)"
        );
        return Err(2);
    }
    Source::load(Path::new(path)).map_err(|e| {
        eprintln!("error: cannot read `{path}`: {e}");
        2
    })
}

fn report(source: &Source, diags: &[Diagnostic]) {
    for d in diags {
        eprintln!("{}", d.render(source));
    }
    let n = diags.len();
    eprintln!("aborting due to {n} error{}", if n == 1 { "" } else { "s" });
}

fn single_path<'a>(args: &'a [String], command: &str) -> Result<&'a str, i32> {
    match args {
        [path] => Ok(path),
        _ => {
            eprintln!("error: `sf {command}` expects exactly one file\n\n{USAGE}");
            Err(2)
        }
    }
}

fn cmd_check(args: &[String]) -> i32 {
    let path = match single_path(args, "check") {
        Ok(p) => p,
        Err(code) => return code,
    };
    let source = match load(path) {
        Ok(s) => s,
        Err(code) => return code,
    };
    match check_source(&source) {
        Ok(_) => {
            println!("ok: no errors found in {}", source.name);
            0
        }
        Err(diags) => {
            report(&source, &diags);
            1
        }
    }
}

fn cmd_run(args: &[String]) -> i32 {
    let path = match single_path(args, "run") {
        Ok(p) => p,
        Err(code) => return code,
    };
    if path.ends_with(".sfb") {
        eprintln!("error: running bytecode (`.sfb`) is not implemented yet; the ScriptForge VM does not exist so far");
        return 2;
    }
    let source = match load(path) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let program = match check_source(&source) {
        Ok(p) => p,
        Err(diags) => {
            report(&source, &diags);
            return 1;
        }
    };
    if program.imports_web() {
        eprintln!(
            "error: `{}` imports `scriptforge.web` and cannot be run directly\n  = note: build it with `sf build {} --target web`",
            source.name, source.name
        );
        return 2;
    }
    let mut out = BufWriter::new(io::stdout());
    let result = interpreter::run(&program, &mut out);
    let _ = out.flush();
    match result {
        Ok(()) => 0,
        Err(d) => {
            report(&source, &[d]);
            1
        }
    }
}

fn cmd_build(args: &[String]) -> i32 {
    let mut file: Option<&str> = None;
    let mut target: Option<&str> = None;
    let mut out_dir: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--target" || a == "--out" {
            let Some(value) = args.get(i + 1) else {
                eprintln!("error: `{a}` needs a value");
                return 2;
            };
            if a == "--target" {
                target = Some(value);
            } else {
                out_dir = Some(value);
            }
            i += 2;
        } else if let Some(t) = a.strip_prefix("--target=") {
            target = Some(t);
            i += 1;
        } else if let Some(o) = a.strip_prefix("--out=") {
            out_dir = Some(o);
            i += 1;
        } else if a.starts_with('-') {
            eprintln!("error: unknown option `{a}`");
            return 2;
        } else if file.is_none() {
            file = Some(a);
            i += 1;
        } else {
            eprintln!("error: `sf build` expects exactly one file");
            return 2;
        }
    }
    let Some(file) = file else {
        eprintln!("error: `sf build` expects a file\n\n{USAGE}");
        return 2;
    };
    let Some(target_name) = target else {
        eprintln!("error: `sf build` needs `--target web|native|bytecode`");
        return 2;
    };
    let Some(target) = Target::parse(target_name) else {
        eprintln!("error: unknown target `{target_name}` (expected web, native or bytecode)");
        return 2;
    };
    if out_dir.is_some() && target != Target::Web {
        eprintln!("error: `--out` is only used by the web target");
        return 2;
    }
    let source = match load(file) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let program = match check_source(&source) {
        Ok(p) => p,
        Err(diags) => {
            report(&source, &diags);
            return 1;
        }
    };
    let out_dir = Path::new(out_dir.unwrap_or("dist"));
    match backend::build(target, &program, out_dir) {
        Ok(files) => {
            for f in files {
                println!("wrote {}", f.display());
            }
            0
        }
        Err(BuildError::NotImplemented(msg)) => {
            eprintln!("error: {msg}");
            2
        }
        Err(BuildError::Io(msg)) => {
            eprintln!("error: {msg}");
            1
        }
    }
}
