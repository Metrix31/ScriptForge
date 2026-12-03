//! Backend selection.
//!
//! The web, native and bytecode backends are NOT implemented yet. This module
//! only defines the target names so the CLI can validate `--target` and report
//! an honest "not implemented" error instead of pretending to build.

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

/// Generates output for `target`. Currently always reports that the target
/// is not implemented.
pub fn build(target: Target, _program: &Program) -> Result<(), String> {
    Err(format!(
        "the `{}` target is not implemented yet",
        target.name()
    ))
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
