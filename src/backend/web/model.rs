//! Page model shared by the HTML, CSS and JavaScript generators.

use crate::ast::{ExprKind, Program, Prop, StmtKind, WebBlock, WebBody};

pub const DEFAULT_TITLE: &str = "ScriptForge App";

#[derive(Debug, Default)]
pub struct Page {
    pub title: String,
    /// CSS declarations of the top-level `style:` blocks (applied to `body`).
    pub body_style: Vec<(String, String)>,
    pub elements: Vec<Element>,
}

#[derive(Debug)]
pub struct Element {
    /// `heading`, `paragraph`, `button`, `link`, `image`, `input` or `box`.
    pub kind: String,
    /// The HTML id: the user's `id`, or an automatic `sf-N` if one is needed.
    pub id: Option<String>,
    pub text: String,
    pub level: i128,
    /// Extra HTML attributes in a stable order.
    pub attrs: Vec<(String, String)>,
    pub style: Vec<(String, String)>,
    /// (DOM event name, ScriptForge function name)
    pub handlers: Vec<(String, String)>,
    pub children: Vec<Element>,
}

pub fn build(program: &Program) -> Page {
    let mut page = Page {
        title: DEFAULT_TITLE.to_string(),
        ..Page::default()
    };
    let mut next_id = 0usize;
    for stmt in &program.stmts {
        let StmtKind::Web(block) = &stmt.kind else {
            continue;
        };
        match (&block.name[..], &block.body) {
            ("title", WebBody::Title(e)) => {
                if let ExprKind::Str(s) = &e.kind {
                    page.title = s.clone();
                }
            }
            ("script", _) => {}
            ("style", WebBody::Props { props, .. }) => page.body_style.extend(declarations(props)),
            (_, WebBody::Props { .. }) => page.elements.push(element(block, &mut next_id)),
            _ => {}
        }
    }
    page
}

fn element(block: &WebBlock, next_id: &mut usize) -> Element {
    let mut el = Element {
        kind: block.name.clone(),
        id: None,
        text: String::new(),
        level: 1,
        attrs: Vec::new(),
        style: Vec::new(),
        handlers: Vec::new(),
        children: Vec::new(),
    };
    let WebBody::Props { props, blocks } = &block.body else {
        return el;
    };
    let mut input_type = None;
    for p in props {
        let text = match &p.value.kind {
            ExprKind::Str(s) => s.clone(),
            _ => String::new(),
        };
        match p.name.as_str() {
            "text" => el.text = text,
            "id" => el.id = Some(text),
            "level" => {
                if let ExprKind::Int(v) = p.value.kind {
                    el.level = v;
                }
            }
            "type" => input_type = Some(text),
            "href" | "src" | "alt" | "placeholder" | "value" => {
                el.attrs.push((p.name.clone(), text));
            }
            "onclick" | "oninput" | "onchange" => {
                if let ExprKind::Var(f) = &p.value.kind {
                    el.handlers.push((p.name[2..].to_string(), f.clone()));
                }
            }
            _ => {}
        }
    }
    if el.kind == "input" {
        el.attrs.insert(
            0,
            (
                "type".to_string(),
                input_type.unwrap_or_else(|| "text".to_string()),
            ),
        );
    }
    if el.kind == "image" && !el.attrs.iter().any(|(k, _)| k == "alt") {
        el.attrs.push(("alt".to_string(), String::new()));
    }
    for b in blocks {
        if b.name == "style" {
            if let WebBody::Props { props, .. } = &b.body {
                el.style.extend(declarations(props));
            }
        }
    }
    // Automatic ids are assigned depth-first, before the children.
    if el.id.is_none() && (!el.style.is_empty() || !el.handlers.is_empty()) {
        *next_id += 1;
        el.id = Some(format!("sf-{next_id}"));
    }
    for b in blocks {
        if b.name != "style" {
            let child = element(b, next_id);
            el.children.push(child);
        }
    }
    el
}

/// Properties whose numbers are written without a `px` unit.
const UNITLESS: &[&str] = &[
    "opacity",
    "z_index",
    "line_height",
    "font_weight",
    "flex",
    "flex_grow",
    "flex_shrink",
    "order",
    "zoom",
];

fn declarations(props: &[Prop]) -> Vec<(String, String)> {
    props
        .iter()
        .filter_map(|p| {
            let value = match &p.value.kind {
                ExprKind::Str(s) => s.trim().to_string(),
                ExprKind::Int(v) => with_unit(&p.name, v.to_string(), *v == 0),
                ExprKind::Double(v) => with_unit(&p.name, format!("{v}"), *v == 0.0),
                _ => return None,
            };
            Some((p.name.replace('_', "-"), value))
        })
        .collect()
}

fn with_unit(prop: &str, number: String, is_zero: bool) -> String {
    if is_zero || UNITLESS.contains(&prop) {
        number
    } else {
        format!("{number}px")
    }
}
