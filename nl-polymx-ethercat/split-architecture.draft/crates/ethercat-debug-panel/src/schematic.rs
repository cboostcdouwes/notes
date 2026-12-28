//! A machine's own drawing, as an SVG file given at the start. The page lays the readings over
//! it. The file comes from a disk and ends up inside the page, so one that could run script
//! or fetch from elsewhere is refused here, before the program serves anything.

use std::fmt;
use std::path::Path;

/// Elements that carry or run something other than a drawing.
const REFUSED_ELEMENTS: [&str; 5] = ["script", "foreignobject", "iframe", "embed", "object"];
/// Attributes that refer to something. Their value has to stay inside the file.
const REFERENCES: [&str; 2] = ["href", "src"];
/// The attribute by which an element of the drawing names the target it shows.
const TARGET_ATTRIBUTE: &str = "data-target";

/// A drawing that passed [`Schematic::read`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schematic {
    svg: String,
    /// The targets its elements name, each once, in the file's order.
    targets: Vec<String>,
}

/// Why a file given as a schematic is not served.
#[derive(Debug)]
pub enum NotServed {
    Unreadable(std::io::Error),
    Refused(Refused),
}

impl fmt::Display for NotServed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotServed::Unreadable(error) => write!(f, "it cannot be read: {error}"),
            NotServed::Refused(refused) => refused.fmt(f),
        }
    }
}

impl std::error::Error for NotServed {}

/// Why a file is not served as a schematic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Its first element is not `svg`.
    NotADrawing,
    /// An element that can run script or bring in another document.
    Element(String),
    /// An attribute that runs script on an event.
    EventAttribute(String),
    /// A reference to something outside the file.
    OutsideReference(String),
    /// A document type or an entity declaration, which can hide any of the above.
    Declaration,
    /// A tag that does not end.
    Unfinished,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::NotADrawing => write!(f, "its first element is not <svg>"),
            Refused::Element(name) => write!(f, "it has a <{name}> element"),
            Refused::EventAttribute(name) => write!(f, "it has the event attribute {name}"),
            Refused::OutsideReference(value) => write!(f, "it refers to {value}, outside the file"),
            Refused::Declaration => write!(f, "it has a document type or an entity declaration"),
            Refused::Unfinished => write!(f, "a tag in it does not end"),
        }
    }
}

/// A name without its namespace prefix, in lower case.
fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase()
}

/// Whether a reference stays inside the file: a fragment, or an image the file carries itself.
fn stays_inside(value: &str) -> bool {
    let value = value.trim();
    value.starts_with('#') || value.to_ascii_lowercase().starts_with("data:image/")
}

/// The attributes of a tag's text after its name, as name and value.
fn attributes(mut rest: &str) -> Result<Vec<(String, String)>, Refused> {
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return Ok(found);
        }
        let name_end = rest.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(rest.len());
        let (name, after) = rest.split_at(name_end);
        let after = after.trim_start();
        let Some(after) = after.strip_prefix('=') else {
            found.push((name.to_owned(), String::new()));
            rest = after;
            continue;
        };
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'').ok_or(Refused::Unfinished)?;
        let value_end = after[1..].find(quote).ok_or(Refused::Unfinished)?;
        found.push((name.to_owned(), after[1..=value_end].to_owned()));
        rest = &after[value_end + 2..];
    }
}

/// Where a tag that starts at the start of `text` ends: its `>` outside any quoted value.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None, '>') => return Some(at),
            _ => {}
        }
    }
    None
}

impl Schematic {
    /// Takes the file at `path` as a schematic, or says why not.
    pub fn of_file(path: &Path) -> Result<Schematic, NotServed> {
        let svg = std::fs::read_to_string(path).map_err(NotServed::Unreadable)?;
        Schematic::read(&svg).map_err(NotServed::Refused)
    }

    /// Takes `svg` as a schematic, or says why not.
    pub fn read(svg: &str) -> Result<Schematic, Refused> {
        let mut rest = svg;
        let mut first = true;
        let mut targets: Vec<String> = Vec::new();
        while let Some(start) = rest.find('<') {
            rest = &rest[start..];
            let skipped = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
                .into_iter()
                .find(|(open, _)| rest.starts_with(open));
            if let Some((open, close)) = skipped {
                let end = rest[open.len()..].find(close).ok_or(Refused::Unfinished)?;
                rest = &rest[open.len() + end + close.len()..];
                continue;
            }
            if rest.starts_with("<!") {
                return Err(Refused::Declaration);
            }
            let end = tag_end(rest).ok_or(Refused::Unfinished)?;
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            if tag.starts_with('/') {
                continue;
            }
            let name_end = tag.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tag.len());
            let name = local(&tag[..name_end]);
            if std::mem::take(&mut first) && name != "svg" {
                return Err(Refused::NotADrawing);
            }
            if REFUSED_ELEMENTS.contains(&name.as_str()) {
                return Err(Refused::Element(name));
            }
            for (attribute, value) in attributes(&tag[name_end..])? {
                if attribute.to_ascii_lowercase().starts_with("on") {
                    return Err(Refused::EventAttribute(attribute));
                }
                if REFERENCES.contains(&local(&attribute).as_str()) && !stays_inside(&value) {
                    return Err(Refused::OutsideReference(value));
                }
                if attribute == TARGET_ATTRIBUTE && !targets.contains(&value) {
                    targets.push(value);
                }
            }
        }
        match first {
            true => Err(Refused::NotADrawing),
            false => Ok(Schematic { svg: svg.to_owned(), targets }),
        }
    }

    /// The targets the drawing's elements name, each once, in the file's order.
    pub fn targets(&self) -> &[String] {
        &self.targets
    }

    pub fn svg(&self) -> &str {
        &self.svg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(svg: &str) -> Refused {
        Schematic::read(svg).expect_err("the file is refused")
    }

    #[test]
    fn a_plain_drawing_is_taken_as_it_is() {
        let svg = r##"<?xml version="1.0"?><!-- a rail --><svg xmlns="http://www.w3.org/2000/svg">
            <defs><g id="lamp"><circle r="4"/></g></defs>
            <use href="#lamp" data-target="Green"/><text data-target="A.position">a > b</text></svg>"##;
        assert_eq!(Schematic::read(svg).unwrap().svg(), svg);
    }

    #[test]
    fn the_targets_a_drawing_names_are_told_each_once_in_the_files_order() {
        let svg = r#"<svg><rect data-target="Sled"/><text data-target='Sled.position'/><circle data-target="Sled"/></svg>"#;
        assert_eq!(Schematic::read(svg).unwrap().targets(), ["Sled", "Sled.position"]);
    }

    #[test]
    fn a_file_that_is_not_there_is_not_served() {
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-drawing.svg");
        assert!(matches!(Schematic::of_file(&missing), Err(NotServed::Unreadable(_))));
    }

    #[test]
    fn a_drawing_is_read_from_its_file_and_names_targets() {
        let svg = r#"<svg><rect data-target="Lamp"/></svg>"#;
        let file = std::env::temp_dir().join(format!("a-drawing-read-from-its-file-{}.svg", std::process::id()));
        std::fs::write(&file, svg).unwrap();
        let read = Schematic::of_file(&file);
        std::fs::remove_file(&file).unwrap();
        let read = read.unwrap();
        assert_eq!(read.svg(), svg);
        assert_eq!(read.targets(), ["Lamp"]);
    }

    #[test]
    fn a_file_whose_first_element_is_not_a_drawing_is_refused() {
        assert_eq!(refused("<html><svg/></html>"), Refused::NotADrawing);
        assert_eq!(refused("no drawing at all"), Refused::NotADrawing);
    }

    #[test]
    fn a_drawing_with_a_script_element_is_refused_whatever_its_case_or_prefix() {
        for script in ["<script>alert(1)</script>", "<SCRIPT/>", "<svg:script href='#a'/>"] {
            let svg = format!("<svg>{script}</svg>");
            assert_eq!(refused(&svg), Refused::Element("script".into()), "{script}");
        }
    }

    #[test]
    fn a_drawing_that_brings_in_another_document_is_refused() {
        assert_eq!(refused("<svg><foreignObject/></svg>"), Refused::Element("foreignobject".into()));
        assert_eq!(refused("<svg><iframe/></svg>"), Refused::Element("iframe".into()));
    }

    #[test]
    fn a_drawing_with_an_event_attribute_is_refused() {
        let svg = r#"<svg><rect width="1" OnClick="alert(1)"/></svg>"#;
        assert_eq!(refused(svg), Refused::EventAttribute("OnClick".into()));
        assert_eq!(refused("<svg onload='x()'/>"), Refused::EventAttribute("onload".into()));
    }

    #[test]
    fn a_reference_to_something_outside_the_file_is_refused() {
        for outside in ["javascript:alert(1)", "https://example.org/a.svg#b", " other.svg"] {
            let svg = format!(r#"<svg><a xlink:href="{outside}"/></svg>"#);
            assert_eq!(refused(&svg), Refused::OutsideReference(outside.into()), "{outside}");
        }
        assert!(Schematic::read(r#"<svg><image href="data:image/png;base64,AAAA"/></svg>"#).is_ok());
    }

    #[test]
    fn a_document_type_or_an_entity_declaration_is_refused() {
        let hidden = r#"<!DOCTYPE svg [ <!ENTITY x "<script/>"> ]><svg>&x;</svg>"#;
        assert_eq!(refused(hidden), Refused::Declaration);
    }

    #[test]
    fn a_closing_bracket_inside_a_quoted_value_does_not_end_its_tag() {
        let svg = r#"<svg><text data-note="a > b" onclick="x()">t</text></svg>"#;
        assert_eq!(refused(svg), Refused::EventAttribute("onclick".into()));
    }

    #[test]
    fn a_tag_that_does_not_end_is_refused() {
        assert_eq!(refused("<svg><rect width='1"), Refused::Unfinished);
    }
}
