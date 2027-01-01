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
    decode_with(text, false)
}

/// Decode the five predefined entities and numeric character references
/// (`&#65;` and `&#x41;`). Other ampersands are kept as written.
///
/// The API emits numeric references in display text (for example an office
/// name containing `&#x26;`). A factbook body is double encoded on purpose:
/// its own `&#59407;` markup arrives as `&amp;#59407;`, and one decode pass
/// restores the factbook text instead of rendering it.
pub fn decode_entities_full(text: &str) -> String {
    decode_with(text, true)
}

fn decode_with(text: &str, numeric: bool) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    const PREDEFINED: [(&str, char); 5] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let replaced = PREDEFINED
            .iter()
            .find(|(entity, _)| tail.starts_with(entity));
        match replaced {
            Some((entity, ch)) => {
                out.push(*ch);
                rest = &tail[entity.len()..];
            }
            None => {
                let decoded = if numeric { decode_numeric(tail) } else { None };
                match decoded {
                    Some((ch, len)) => {
                        out.push(ch);
                        rest = &tail[len..];
                    }
                    None => {
                        out.push('&');
                        rest = &tail[1..];
                    }
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// Decode one numeric reference at the start of `tail`. Returns the
/// character and the number of bytes consumed, or None when `tail` does not
/// start with a valid `&#...;` or `&#x...;` reference.
fn decode_numeric(tail: &str) -> Option<(char, usize)> {
    let rest = tail.strip_prefix("&#")?;
    let (digits, radix, offset) = match rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
        Some(hex) => (hex, 16, 3),
        None => (rest, 10, 2),
    };
    let end = digits.find(';')?;
    if end == 0 || !digits[..end].bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(&digits[..end], radix).ok()?;
    let ch = char::from_u32(value)?;
    Some((ch, offset + end + 1))
}

/// Raw text between the opening and closing tag of every `<tag>...</tag>`
/// element, in document order. Opening tags may carry attributes. Elements
/// nested inside another element of the same name are not supported; no
/// shard used by this client needs them.
pub fn element_inners<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = xml;
    loop {
        let prefix = format!("<{tag}");
        let Some(start) = rest.find(prefix.as_str()) else {
            break;
        };
        let after_name = start + prefix.len();
        let Some(next) = rest[after_name..].chars().next() else {
            break;
        };
        if next != '>' && !next.is_whitespace() {
            rest = &rest[after_name..];
            continue;
        }
        let Some(open_offset) = rest[after_name..].find('>') else {
            break;
        };
        let open_end = after_name + open_offset + 1;
        let close = format!("</{tag}>");
        let Some(close_offset) = rest[open_end..].find(&close) else {
            break;
        };
        let body_end = open_end + close_offset;
        out.push(&rest[open_end..body_end]);
        rest = &rest[body_end + close.len()..];
    }
    out
}

/// Decoded, trimmed text of every `<tag>...</tag>` element.
pub fn element_texts(xml: &str, tag: &str) -> Vec<String> {
    element_inners(xml, tag)
        .into_iter()
        .map(|inner| decode_entities_full(inner).trim().to_string())
        .collect()
}

/// Decoded, trimmed text of the first `<tag>...</tag>` element, or None.
pub fn first_element_text(xml: &str, tag: &str) -> Option<String> {
    element_inners(xml, tag)
        .into_iter()
        .next()
        .map(|inner| decode_entities_full(inner).trim().to_string())
}

/// Value of an attribute on the first `<tag ...>` element, or None when the
/// element or the attribute is absent.
pub fn element_attribute<'a>(xml: &'a str, tag: &str, attribute: &str) -> Option<&'a str> {
    let prefix = format!("<{tag}");
    let start = xml.find(prefix.as_str())?;
    let after_name = start + prefix.len();
    let next = xml[after_name..].chars().next()?;
    if next != '>' && !next.is_whitespace() {
        return None;
    }
    let open_offset = xml[after_name..].find('>')?;
    let open_tag = &xml[start..after_name + open_offset];
    let pattern = format!("{attribute}=\"");
    let value_start = open_tag.find(pattern.as_str())? + pattern.len();
    let value_end = open_tag[value_start..].find('"')? + value_start;
    Some(&open_tag[value_start..value_end])
}

/// Remove one CDATA wrapper from a trimmed element body. Other text is
/// returned unchanged.
pub fn strip_cdata(text: &str) -> &str {
    let trimmed = text.trim();
    match trimmed
        .strip_prefix("<![CDATA[")
        .and_then(|body| body.strip_suffix("]]>"))
    {
        Some(body) => body,
        None => trimmed,
    }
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

    #[test]
    fn full_decode_handles_numeric_references() {
        assert_eq!(decode_entities_full("&#65;&#x42;"), "AB");
        assert_eq!(
            decode_entities_full("Vice &#x26; Minister"),
            "Vice & Minister"
        );
        assert_eq!(
            decode_entities_full("bad &#xZZ; &#999999999;"),
            "bad &#xZZ; &#999999999;"
        );
        assert_eq!(decode_entities_full("plain"), "plain");
    }

    #[test]
    fn full_decode_unwraps_factbook_double_encoding_once() {
        assert_eq!(decode_entities_full("&amp;#59407;"), "&#59407;");
    }

    #[test]
    fn inners_find_repeated_elements_and_skip_longer_names() {
        let xml = "<REGION><OFFICER><NATION>a</NATION></OFFICER><OFFICERS><OFFICER><NATION>b</NATION></OFFICER></OFFICERS></REGION>";
        let officers = element_inners(xml, "OFFICER");
        assert_eq!(officers.len(), 2);
        assert_eq!(
            element_texts(xml, "NATION"),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn inners_accept_attributes_on_the_opening_tag() {
        let xml = "<REGION id=\"x\"><NAME>A &amp; B</NAME></REGION>";
        assert_eq!(first_element_text(xml, "NAME"), Some("A & B".to_string()));
        assert_eq!(element_inners(xml, "REGION").len(), 1);
    }

    #[test]
    fn inners_return_empty_when_absent() {
        assert!(element_inners("<REGION></REGION>", "NAME").is_empty());
        assert_eq!(first_element_text("<REGION></REGION>", "NAME"), None);
    }

    #[test]
    fn attribute_is_read_from_the_opening_tag() {
        let xml = "<REGION id=\"the_north_pacific\"><NAME>X</NAME></REGION>";
        assert_eq!(
            element_attribute(xml, "REGION", "id"),
            Some("the_north_pacific")
        );
        assert_eq!(element_attribute(xml, "REGION", "missing"), None);
        assert_eq!(element_attribute(xml, "NATION", "id"), None);
    }

    #[test]
    fn cdata_wrapper_is_stripped() {
        assert_eq!(strip_cdata("<![CDATA[hello]]>"), "hello");
        assert_eq!(strip_cdata("  plain  "), "plain");
    }
}
