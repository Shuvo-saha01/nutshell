//! Prints the supported-conversions table (Markdown) from the live registry.
//! Used to keep the README in sync:
//!
//!   cargo run -q -p nutshell-core --example support_matrix
//!
//! Read-only: it only inspects `formats::FORMATS` and `registry::ROUTES`.

use nutshell_core::conversion::registry::{Op, Tool, ROUTES};
use nutshell_core::formats::{self, Category, FORMATS};

fn tools_label(tools: &[Tool]) -> String {
    if tools.is_empty() {
        "built-in".into()
    } else {
        tools.iter().map(|t| t.name()).collect::<Vec<_>>().join(" + ")
    }
}

fn main() {
    let categories = [Category::Document, Category::Image, Category::Spreadsheet, Category::Presentation, Category::Media];
    println!("| From | To | Done by |");
    println!("|---|---|---|");
    for cat in categories {
        for f in FORMATS.iter().filter(|f| f.category == cat) {
            let routes: Vec<_> = ROUTES.iter().filter(|r| r.from == f.id && r.op.is_none()).collect();
            if routes.is_empty() {
                continue;
            }
            // Group targets by the external tools they need, keeping registry order.
            let mut groups: Vec<(String, Vec<String>)> = vec![];
            for r in &routes {
                let key = tools_label(r.requires());
                let label = FORMATS.iter().find(|x| x.id == r.to).map(|x| x.label).unwrap_or(r.to).to_string();
                match groups.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, v)) => v.push(label),
                    None => groups.push((key, vec![label])),
                }
            }
            let to = groups.iter().map(|(_, v)| v.join(", ")).collect::<Vec<_>>().join(" · ");
            let by = if groups.len() == 1 {
                groups[0].0.clone()
            } else {
                groups.iter().map(|(k, v)| format!("{k} ({})", v.join(", "))).collect::<Vec<_>>().join("; ")
            };
            let kind = match cat {
                Category::Media if formats::is_video(f.id) => "video".to_string(),
                Category::Media => "audio".to_string(),
                c => c.label().trim_end_matches('s').to_lowercase(),
            };
            println!("| **{}** ({kind}) | {to} | {by} |", f.label);
        }
    }
    // Operations that keep the format, one row each.
    println!();
    println!("| Tool | For | Done by |");
    println!("|---|---|---|");
    for op in Op::ALL {
        let routes: Vec<_> = ROUTES.iter().filter(|r| r.op == Some(op)).collect();
        let mut groups: Vec<(String, Vec<&str>)> = vec![];
        for r in &routes {
            let key = tools_label(r.requires());
            let label = FORMATS.iter().find(|x| x.id == r.from).map(|x| x.label).unwrap_or(r.from);
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(label),
                None => groups.push((key, vec![label])),
            }
        }
        let what = groups.iter().map(|(_, v)| v.join(", ")).collect::<Vec<_>>().join(" · ");
        let by = groups.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>().join("; ");
        println!("| **{}** | {what} | {by} |", op.label());
    }
    let outputs_only: Vec<_> = FORMATS.iter().filter(|f| !ROUTES.iter().any(|r| r.from == f.id)).map(|f| f.label).collect();
    if !outputs_only.is_empty() {
        println!();
        println!("Output only: {}.", outputs_only.join(", "));
    }
    println!();
    let ops = ROUTES.iter().filter(|r| r.op.is_some()).count();
    println!("{} conversion routes and {ops} tool routes in total.", ROUTES.len() - ops);
}
