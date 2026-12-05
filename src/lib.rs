//! ScriptForge compiler prototype.
//!
//! Pipeline implemented so far: source loading -> lexer (with indentation)
//! -> parser -> AST -> semantic analysis / static type checking ->
//! tree-walking interpreter (temporary) or the web backend (HTML/CSS/JS).
//! The IR, bytecode and native backends are NOT implemented yet.

pub mod ast;
pub mod backend;
pub mod cli;
pub mod diagnostics;
pub mod interpreter;
pub mod lexer;
pub mod parser;
pub mod semantic;
pub mod source;
pub mod types;

use std::io::Write;

use ast::Program;
use diagnostics::Diagnostic;
use source::Source;

/// Runs the whole front end (lexer, parser, type checker).
/// Type checking always happens before anything is executed or emitted.
pub fn check_source(source: &Source) -> Result<Program, Vec<Diagnostic>> {
    let tokens = lexer::lex(source).map_err(|d| vec![d])?;
    let program = parser::parse(tokens).map_err(|d| vec![d])?;
    let diagnostics = semantic::check(&program);
    if diagnostics.is_empty() {
        Ok(program)
    } else {
        Err(diagnostics)
    }
}

/// Checks and then executes a program with the prototype interpreter.
pub fn run_source(source: &Source, out: &mut (dyn Write + Send)) -> Result<(), Vec<Diagnostic>> {
    let program = check_source(source)?;
    interpreter::run(&program, out).map_err(|d| vec![d])
}
