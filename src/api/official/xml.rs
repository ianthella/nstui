//! A small reader for the flat XML that the NationStates API returns.
//!
//! This is not a general XML parser. It finds the root element name and the
//! text of a named element, and decodes the five predefined entities. It is
//! used only on responses whose structure is recorded in fixtures. Any
//! response shape it does not expect yields `None` and becomes a typed parse
//! error in the caller. Hand-written on purpose: the shapes are flat, and a
//! parser crate would add binary size for no gain (see DECISIONS.md, M4).

/// Name of the root element, or None when the document has no element.
/// Skips leading whitespace, the XML declaration, and comments.
pub fn root_element_name(xml: &str) -> Option<&str> {
    let mut rest = xml.trim_start();
    loop {
        let after_lt = rest.strip_prefix('<')?;
        if let Some(after) = after_lt.strip_prefix('?') {
            let end = after.find("?>")?;
            rest = after[end + 2..].trim_start();
        } else if let Some(after) = after_lt.strip_prefix("!--") {
            let end = after.find("-->")?;
            rest = after[end + 3..].trim_start();
        } else {
            break;
        }
    }
    let rest = rest.strip_prefix('<')?;
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(name)
}

/// Trimmed text of the first `<tag>...</tag>` element with no attributes.
/// Returns None when either tag is missing. The text is not entity-decoded;
/// call `decode_entities` on the result.
pub fn element_text<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim())
}

/// Decode `&amp;`, `&lt;`, `&gt;`, `&quot;`, and `&apos;`. Other ampersands
/// are kept as written.
pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let replaced = [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&apos;", '\''),
        ]
        .iter()
        .find(|(entity, _)| tail.starts_with(entity));
        match replaced {
            Some((entity, ch)) => {
                out.push(*ch);
                rest = &tail[entity.len()..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_name_skips_declaration_and_whitespace() {
        let xml =
            "  <?xml version=\"1.0\"?>\n<!-- note -->\n<NATION id=\"x\">\n<NAME>X</NAME></NATION>";
        assert_eq!(root_element_name(xml), Some("NATION"));
    }

    #[test]
    fn root_name_rejects_non_element_text() {
        assert_eq!(root_element_name("13\n"), None);
        assert_eq!(root_element_name(""), None);
        assert_eq!(root_element_name("<>"), None);
        assert_eq!(root_element_name("< NATION>"), None);
    }

    #[test]
    fn element_text_finds_first_match_and_trims() {
        let xml = "<NATION id=\"a\">\n<NAME>  Test  </NAME>\n<REGION>R</REGION>\n</NATION>";
        assert_eq!(element_text(xml, "NAME"), Some("Test"));
        assert_eq!(element_text(xml, "REGION"), Some("R"));
        assert_eq!(element_text(xml, "POPULATION"), None);
    }

    #[test]
    fn element_text_requires_both_tags() {
        assert_eq!(element_text("<NAME>open only", "NAME"), None);
    }

    #[test]
    fn decode_handles_predefined_entities() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;"),
            "a & b <c> \"d\" 'e'"
        );
    }

    #[test]
    fn decode_keeps_unknown_ampersands() {
        assert_eq!(decode_entities("R&D &#65; &amp"), "R&D &#65; &amp");
        assert_eq!(decode_entities("plain"), "plain");
    }
}
