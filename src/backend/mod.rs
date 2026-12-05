//! Backend selection.
//!
//! * `web`      - implemented: emits `index.html`, `style.css` and `script.js`.
//! * `native`   - NOT implemented yet.
//! * `bytecode` - NOT implemented yet.

pub mod web;

use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::Program;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Web,
    Native,
    Bytecode,
}

impl Target {
    pub fn parse(name: &str) -> Option<Target> {
        match name {
            "web" => Some(Target::Web),
            "native" => Some(Target::Native),
            "bytecode" => Some(Target::Bytecode),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Target::Web => "web",
            Target::Native => "native",
            Target::Bytecode => "bytecode",
        }
    }
}

#[derive(Debug)]
pub enum BuildError {
    /// The target exists in the design but has no backend yet.
    NotImplemented(String),
    /// Writing the output failed.
    Io(String),
}

/// Builds `program` for `target` into `out_dir` and returns the written files.
pub fn build(
    target: Target,
    program: &Program,
    out_dir: &Path,
) -> Result<Vec<PathBuf>, BuildError> {
    match target {
        Target::Web => {
            let output = web::generate(program);
            fs::create_dir_all(out_dir).map_err(|e| {
                BuildError::Io(format!("cannot create `{}`: {e}", out_dir.display()))
            })?;
            let mut written = Vec::new();
            for (name, content) in [
                ("index.html", &output.html),
                ("style.css", &output.css),
                ("script.js", &output.js),
            ] {
                let path = out_dir.join(name);
                fs::write(&path, content).map_err(|e| {
                    BuildError::Io(format!("cannot write `{}`: {e}", path.display()))
                })?;
                written.push(path);
            }
            Ok(written)
        }
        other => Err(BuildError::NotImplemented(format!(
            "the `{}` target is not implemented yet",
            other.name()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_target_names() {
        assert_eq!(Target::parse("web"), Some(Target::Web));
        assert_eq!(Target::parse("native"), Some(Target::Native));
        assert_eq!(Target::parse("bytecode"), Some(Target::Bytecode));
        assert_eq!(Target::parse("wasm"), None);
    }
}
