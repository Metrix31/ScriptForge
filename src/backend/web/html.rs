//! HTML generation.

use super::model::{Element, Page};

pub fn render(page: &Page) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n");
    out.push_str("<html lang=\"en\">\n");
    out.push_str("<head>\n");
    out.push_str("  <meta charset=\"utf-8\">\n");
    out.push_str("  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str(&format!("  <title>{}</title>\n", escape_text(&page.title)));
    out.push_str("  <link rel=\"stylesheet\" href=\"style.css\">\n");
    out.push_str("  <script src=\"script.js\" defer></script>\n");
    out.push_str("</head>\n");
    out.push_str("<body>\n");
    for el in &page.elements {
        render_element(el, 1, &mut out);
    }
    out.push_str("</body>\n");
    out.push_str("</html>\n");
    out
}

pub fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn escape_attr(s: &str) -> String {
    escape_text(s).replace('"', "&quot;").replace('\'', "&#39;")
}

fn attrs(el: &Element) -> String {
    let mut out = String::new();
    if let Some(id) = &el.id {
        out.push_str(&format!(" id=\"{}\"", escape_attr(id)));
    }
    for (k, v) in &el.attrs {
        out.push_str(&format!(" {k}=\"{}\"", escape_attr(v)));
    }
    out
}

fn render_element(el: &Element, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    let text = escape_text(&el.text);
    let a = attrs(el);
    match el.kind.as_str() {
        "heading" => out.push_str(&format!("{pad}<h{0}{a}>{text}</h{0}>\n", el.level)),
        "paragraph" => out.push_str(&format!("{pad}<p{a}>{text}</p>\n")),
        "button" => out.push_str(&format!(
            "{pad}<button type=\"button\"{a}>{text}</button>\n"
        )),
        "link" => out.push_str(&format!("{pad}<a{a}>{text}</a>\n")),
        "image" => out.push_str(&format!("{pad}<img{a}>\n")),
        "input" => out.push_str(&format!("{pad}<input{a}>\n")),
        _ => {
            out.push_str(&format!("{pad}<div{a}>\n"));
            for child in &el.children {
                render_element(child, depth + 1, out);
            }
            out.push_str(&format!("{pad}</div>\n"));
        }
    }
}
