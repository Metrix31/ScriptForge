//! Validation of the web blocks (`title:`, `style:`, element blocks).
//!
//! The grammar of the web language is a proposal (SPEC.md section 7.1 lists it
//! as unspecified). Everything accepted here is documented in README.md.

use std::collections::HashSet;

use super::{Checker, Ret};
use crate::ast::{ExprKind, Prop, Stmt, StmtKind, WebBlock, WebBody};
use crate::diagnostics::Diagnostic;

/// Element block names understood by the web target.
pub const ELEMENTS: &[&str] = &[
    "heading",
    "paragraph",
    "button",
    "link",
    "image",
    "input",
    "box",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Id,
    Level,
    InputType,
    Handler,
}

struct Spec {
    props: Vec<(&'static str, Kind, bool)>,
    children: bool,
}

fn spec(element: &str) -> Option<Spec> {
    use Kind::*;
    let (mut props, children): (Vec<(&'static str, Kind, bool)>, bool) = match element {
        "heading" => (vec![("text", Text, true), ("level", Level, false)], false),
        "paragraph" => (vec![("text", Text, true)], false),
        "button" => (vec![("text", Text, true)], false),
        "link" => (vec![("text", Text, true), ("href", Text, true)], false),
        "image" => (vec![("src", Text, true), ("alt", Text, false)], false),
        "input" => (
            vec![
                ("placeholder", Text, false),
                ("value", Text, false),
                ("type", InputType, false),
                ("oninput", Handler, false),
                ("onchange", Handler, false),
            ],
            false,
        ),
        "box" => (vec![], true),
        _ => return None,
    };
    props.push(("id", Id, false));
    props.push(("onclick", Handler, false));
    Some(Spec { props, children })
}

pub(super) fn collect_element_ids(c: &mut Checker, stmts: &[Stmt]) {
    for s in stmts {
        if let StmtKind::Web(b) = &s.kind {
            collect_block(c, b);
        }
    }
}

fn collect_block(c: &mut Checker, b: &WebBlock) {
    if b.name == "style" {
        return;
    }
    if let WebBody::Props { props, blocks } = &b.body {
        for p in props {
            if p.name == "id" {
                if let ExprKind::Str(s) = &p.value.kind {
                    c.element_ids.insert(s.clone());
                }
            }
        }
        for n in blocks {
            collect_block(c, n);
        }
    }
}

pub fn valid_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub(super) fn check_block(c: &mut Checker, block: &WebBlock, top: bool) {
    match block.name.as_str() {
        "title" => {
            if !top {
                c.error(Diagnostic::error(
                    "`title:` can only appear at the top level",
                    block.name_span,
                ));
                return;
            }
            if c.has_title {
                c.error(
                    Diagnostic::error("the page already has a `title:`", block.name_span)
                        .with_label("duplicate title"),
                );
            }
            c.has_title = true;
            if let WebBody::Title(e) = &block.body {
                if !matches!(e.kind, ExprKind::Str(_)) {
                    c.error(
                        Diagnostic::error("the title must be a string literal", e.span)
                            .with_label("e.g. \"My Website\""),
                    );
                }
            }
        }
        "script" => c.error(
            Diagnostic::error(
                "`script:` can only appear at the top level of a web module",
                block.name_span,
            )
            .with_label("not allowed inside an element"),
        ),
        "style" => check_style(c, block),
        name => check_element(c, block, name),
    }
}

fn check_element(c: &mut Checker, block: &WebBlock, name: &str) {
    let Some(spec) = spec(name) else {
        c.error(
            Diagnostic::error(format!("unknown web block `{name}`"), block.name_span)
                .with_label("not a title, style, script or element block")
                .with_note(format!(
                    "available blocks: title, style, script, {}",
                    ELEMENTS.join(", ")
                )),
        );
        return;
    };
    let WebBody::Props { props, blocks } = &block.body else {
        return;
    };

    let mut seen: HashSet<&str> = HashSet::new();
    for p in props {
        if !seen.insert(p.name.as_str()) {
            c.error(
                Diagnostic::error(format!("property `{}` is set twice", p.name), p.name_span)
                    .with_label("duplicate property"),
            );
            continue;
        }
        match spec.props.iter().find(|(n, ..)| *n == p.name) {
            Some((_, kind, _)) => check_prop(c, p, *kind),
            None => c.error(
                Diagnostic::error(
                    format!("unknown property `{}` for `{name}`", p.name),
                    p.name_span,
                )
                .with_label("not a property of this element")
                .with_note(format!(
                    "valid properties: {}",
                    spec.props
                        .iter()
                        .map(|(n, ..)| *n)
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            ),
        }
    }
    for (prop, _, required) in &spec.props {
        if *required && !seen.contains(prop) {
            c.error(
                Diagnostic::error(
                    format!("`{name}` needs the property `{prop}`"),
                    block.name_span,
                )
                .with_label(format!("add `{prop} = \"...\"`")),
            );
        }
    }

    for n in blocks {
        if n.name == "style" {
            check_style(c, n);
        } else if spec.children {
            check_block(c, n, false);
        } else {
            c.error(
                Diagnostic::error(
                    format!("`{name}` cannot contain nested `{}`", n.name),
                    n.name_span,
                )
                .with_label("nesting is not allowed here")
                .with_note("only `box:` can contain other elements"),
            );
        }
    }
}

fn check_prop(c: &mut Checker, p: &Prop, kind: Kind) {
    match kind {
        Kind::Text => {
            if !matches!(p.value.kind, ExprKind::Str(_)) {
                c.error(
                    Diagnostic::error(
                        format!("`{}` must be a string literal", p.name),
                        p.value.span,
                    )
                    .with_label("expected a string like \"text\"")
                    .with_note("to change content at runtime, give the element an `id` and call `set_text(\"id\", ...)` from a script"),
                );
            }
        }
        Kind::Id => match &p.value.kind {
            ExprKind::Str(s) => {
                if !valid_id(s) || s.starts_with("sf-") {
                    c.error(
                        Diagnostic::error(format!("invalid element id `{s}`"), p.value.span)
                            .with_label("invalid id")
                            .with_note("ids start with a letter and contain letters, digits, `_` or `-`; the prefix `sf-` is reserved"),
                    );
                } else if !c.seen_ids.insert(s.clone()) {
                    c.error(
                        Diagnostic::error(format!("the id `{s}` is already used"), p.value.span)
                            .with_label("duplicate id"),
                    );
                }
            }
            _ => c.error(
                Diagnostic::error("`id` must be a string literal", p.value.span)
                    .with_label("expected a string like \"counter\""),
            ),
        },
        Kind::Level => match p.value.kind {
            ExprKind::Int(v) if (1..=6).contains(&v) => {}
            _ => c.error(
                Diagnostic::error("`level` must be an integer from 1 to 6", p.value.span)
                    .with_label("expected 1, 2, 3, 4, 5 or 6"),
            ),
        },
        Kind::InputType => match &p.value.kind {
            ExprKind::Str(s) if ["text", "number", "password", "email"].contains(&s.as_str()) => {}
            _ => c.error(
                Diagnostic::error("invalid input `type`", p.value.span)
                    .with_label("expected \"text\", \"number\", \"password\" or \"email\""),
            ),
        },
        Kind::Handler => match &p.value.kind {
            ExprKind::Var(f) => match c.funcs.get(f) {
                Some(sig) if !sig.builtin && sig.params.is_empty() && sig.ret == Ret::Void => {}
                Some(_) => c.error(
                    Diagnostic::error(
                        format!("`{}` cannot be used as the handler `{}`", f, p.name),
                        p.value.span,
                    )
                    .with_label("handlers take no parameters and return nothing")
                    .with_note(format!("define it as `def {f}():`")),
                ),
                None => c.error(
                    Diagnostic::error(format!("unknown function `{f}`"), p.value.span)
                        .with_label("define it with `def` inside a `script:` block"),
                ),
            },
            _ => c.error(
                Diagnostic::error(
                    format!("`{}` needs the name of a function", p.name),
                    p.value.span,
                )
                .with_label("e.g. `onclick = greet`"),
            ),
        },
    }
}

fn valid_css_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn check_style(c: &mut Checker, block: &WebBlock) {
    let WebBody::Props { props, blocks } = &block.body else {
        return;
    };
    for n in blocks {
        c.error(
            Diagnostic::error("`style:` cannot contain nested blocks", n.name_span)
                .with_label("only `name = value` lines are allowed"),
        );
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for p in props {
        if !valid_css_name(&p.name) {
            c.error(
                Diagnostic::error(format!("invalid style property `{}`", p.name), p.name_span)
                    .with_label("use lowercase names with underscores")
                    .with_note("`font_size` becomes the CSS property `font-size`"),
            );
            continue;
        }
        if !seen.insert(p.name.as_str()) {
            c.error(
                Diagnostic::error(
                    format!("style property `{}` is set twice", p.name),
                    p.name_span,
                )
                .with_label("duplicate property"),
            );
        }
        match &p.value.kind {
            ExprKind::Str(s) => {
                if s.contains(['{', '}', ';', '\n', '\r']) {
                    c.error(
                        Diagnostic::error(
                            format!(
                                "the value of `{}` contains a character that is not allowed",
                                p.name
                            ),
                            p.value.span,
                        )
                        .with_label(
                            "`{`, `}`, `;` and line breaks are not allowed in style values",
                        ),
                    );
                }
            }
            ExprKind::Int(_) | ExprKind::Double(_) => {}
            _ => c.error(
                Diagnostic::error(
                    format!(
                        "the value of `{}` must be a string or number literal",
                        p.name
                    ),
                    p.value.span,
                )
                .with_label("e.g. \"#ffffff\" or 16"),
            ),
        }
    }
}
