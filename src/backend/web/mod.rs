//! Web backend: compiles a checked program to ordinary HTML, CSS and
//! JavaScript files. No runtime is needed in the browser.
//!
//! HTML, CSS and JavaScript generation live in separate modules; they all
//! work from the shared page `model`.

mod css;
mod html;
mod js;
mod model;

use crate::ast::Program;

/// The three generated files.
#[derive(Debug, Clone)]
pub struct WebOutput {
    pub html: String,
    pub css: String,
    pub js: String,
}

/// Generates the web output. The program must have passed the type checker.
pub fn generate(program: &Program) -> WebOutput {
    let page = model::build(program);
    WebOutput {
        html: html::render(&page),
        css: css::render(&page),
        js: js::render(program, &page),
    }
}
