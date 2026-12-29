//! Prépare le texte des messages pour `StyledText`, qui ne gère qu'une partie du Markdown.

use slint::StyledText;

/// Au-delà, l'aperçu coupe : l'export, lui, garde tout.
const MAX_CHARS: usize = 6000;

pub fn styled(text: &str) -> StyledText {
    let short = match text.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => format!("{}…\n\n[suite dans l'export]", &text[..end]),
        None => text.to_owned(),
    };
    let md = simplify(&short);
    StyledText::from_markdown(&md)
        // Un passage refusé ne doit pas faire perdre la mise en forme du reste.
        .or_else(|_| {
            let kept = md.split("\n\n").map(|block| match StyledText::from_markdown(block) {
                Ok(_) => block.to_owned(),
                Err(_) => escape_all(block),
            });
            StyledText::from_markdown(&kept.collect::<Vec<_>>().join("\n\n"))
        })
        .unwrap_or_else(|_| StyledText::from_plain_text(&short))
}

fn escape_all(block: &str) -> String {
    let mut out = String::with_capacity(block.len() + 16);
    for c in block.trim_start().chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Titres en gras, blocs de code et tableaux ligne par ligne, HTML affiché tel quel.
fn simplify(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut in_code = false;
    for line in text.lines() {
        let line = if in_code { line } else { unquote(line) };
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            out.push('\n');
        } else if in_code {
            if !t.is_empty() {
                // Des espaces insécables gardent l'indentation.
                let indent = line.len() - line.trim_start().len();
                out.push_str(&format!("`` {}{} ``  \n", "\u{a0}".repeat(indent), t.replace("``", "` `")));
            }
        } else if t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') {
            let title = t.trim_start_matches('#').trim().replace("**", "");
            out.push_str(&format!("\n**{}**\n\n", escape_html(&title)));
        } else if t.starts_with('|') {
            if !t.chars().all(|c| "|-: ".contains(c)) {
                let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
                out.push_str(&format!("{}  \n", escape_html(&cells.join("  ·  "))));
            }
        } else if t.len() >= 3 && (t.chars().all(|c| c == '-') || t.chars().all(|c| c == '*')) {
            out.push('\n');
        } else {
            out.push_str(&escape_html(line).replace("![", "["));
            // Garde les retours à la ligne simples, sauf avant une ligne vide.
            out.push_str(if t.is_empty() { "\n" } else { "  \n" });
        }
    }
    space_paragraphs(&out)
}

/// Les citations ne sont pas gérées : on garde leur texte.
fn unquote(line: &str) -> &str {
    let mut rest = line;
    while let Some(r) = rest.trim_start().strip_prefix('>') {
        rest = r.strip_prefix(' ').unwrap_or(r);
    }
    rest
}

/// `StyledText` colle les paragraphes : une ligne insécable les sépare, sauf entre deux puces.
fn space_paragraphs(md: &str) -> String {
    let blocks: Vec<&str> = md.split("\n\n").map(|b| b.trim_matches('\n')).filter(|b| !b.trim().is_empty()).collect();
    let is_item = |b: &str| {
        let b = b.trim_start();
        b.starts_with("- ") || b.starts_with("* ") || b.split_once(". ").is_some_and(|(n, _)| n.parse::<u32>().is_ok())
    };
    let mut out = String::with_capacity(md.len() + blocks.len() * 4);
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            let nested = block.starts_with(' ') || is_item(block) && is_item(blocks[i - 1]);
            out.push_str(if nested { "\n\n" } else { "\n\n\u{a0}\n\n" });
        }
        out.push_str(block);
    }
    out
}

/// `<` ouvrirait une balise ; dans du `code`, Markdown l'affiche déjà tel quel.
fn escape_html(line: &str) -> String {
    line.split('`')
        .enumerate()
        .map(|(i, part)| if i % 2 == 0 { part.replace('<', "\\<") } else { part.to_owned() })
        .collect::<Vec<_>>()
        .join("`")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cargo test -p ruche -- --ignored` : mesure le rendu sur les chats de cet ordinateur.
    #[test]
    #[ignore]
    fn real_chats_keep_their_formatting() {
        let lib = ruche_core::Library::load();
        let (mut all, mut whole) = (0, 0);
        let mut why = std::collections::BTreeMap::<String, u32>::new();
        for c in &lib.chats {
            for t in ruche_core::transcript::preview(&c.transcripts, 60).unwrap().0 {
                all += 1;
                match StyledText::from_markdown(&simplify(&t.text)) {
                    Ok(_) => whole += 1,
                    Err(e) => *why.entry(format!("{e:?}").chars().take(110).collect()).or_default() += 1,
                }
            }
        }
        println!("{whole}/{all} messages rendus directement");
        let mut why: Vec<_> = why.into_iter().collect();
        why.sort_by_key(|w| std::cmp::Reverse(w.1));
        why.iter().take(12).for_each(|(e, n)| println!("{n:4} {e}"));
    }

    #[test]
    fn common_markdown_is_accepted() {
        let text = "## Titre **fort**\n\nUn `code <a>` et <b>\n- a\n- b\n\n```rust\nfn x() {\n    y::<u8>();\n}\n```\n\
                    | A | B |\n|---|---|\n| 1 | 2 |\n\n---\n> cité\n>\n> suite\n1. un\n2. [lien](https://a.b)\n";
        let md = simplify(text);
        assert!(StyledText::from_markdown(&md).is_ok(), "{md}\n{:?}", StyledText::from_markdown(&md).err());
    }
}
