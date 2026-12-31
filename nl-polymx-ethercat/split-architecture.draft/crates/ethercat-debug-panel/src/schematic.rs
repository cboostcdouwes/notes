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
    /// It is not well-formed.
    NotXml(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::NotADrawing => write!(f, "its first element is not <svg>"),
            Refused::Element(name) => write!(f, "it has a <{name}> element"),
            Refused::EventAttribute(name) => write!(f, "it has the event attribute {name}"),
            Refused::OutsideReference(value) => write!(f, "it refers to {value}, outside the file"),
            Refused::Declaration => write!(f, "it has a document type or an entity declaration"),
            Refused::NotXml(problem) => write!(f, "it is not well-formed: {problem}"),
        }
    }
}

/// Whether a reference stays inside the file: a fragment, or an image the file carries itself.
fn stays_inside(value: &str) -> bool {
    let value = value.trim();
    value.starts_with('#') || value.to_ascii_lowercase().starts_with("data:image/")
}

impl Schematic {
    /// Takes the file at `path` as a schematic, or says why not.
    pub fn of_file(path: &Path) -> Result<Schematic, NotServed> {
        let svg = std::fs::read_to_string(path).map_err(NotServed::Unreadable)?;
        Schematic::read(&svg).map_err(NotServed::Refused)
    }

    /// Takes `svg` as a schematic, or says why not.
    pub fn read(svg: &str) -> Result<Schematic, Refused> {
        let drawing = roxmltree::Document::parse(svg).map_err(|error| match error {
            roxmltree::Error::DtdDetected => Refused::Declaration,
            other => Refused::NotXml(other.to_string()),
        })?;
        if drawing.root_element().tag_name().name() != "svg" {
            return Err(Refused::NotADrawing);
        }
        let mut targets: Vec<String> = Vec::new();
        for element in drawing.descendants().filter(roxmltree::Node::is_element) {
            let name = element.tag_name().name().to_ascii_lowercase();
            if REFUSED_ELEMENTS.contains(&name.as_str()) {
                return Err(Refused::Element(name));
            }
            for attribute in element.attributes() {
                let (name, value) = (attribute.name().to_ascii_lowercase(), attribute.value().to_owned());
                if name.starts_with("on") {
                    return Err(Refused::EventAttribute(attribute.name().to_owned()));
                }
                if REFERENCES.contains(&name.as_str()) && !stays_inside(&value) {
                    return Err(Refused::OutsideReference(value));
                }
                if name == TARGET_ATTRIBUTE && !targets.contains(&value) {
                    targets.push(value);
                }
            }
        }
        Ok(Schematic { svg: svg.to_owned(), targets })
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
    use rstest::rstest;

    #[test]
    fn a_plain_drawing_is_taken_as_it_is() {
        let svg = r##"<?xml version="1.0"?><!-- a rail --><svg xmlns="http://www.w3.org/2000/svg">
            <defs><g id="lamp"><circle r="4"/></g></defs>
            <use href="#lamp" data-target="Green"/><text data-target="A.position">a > b</text></svg>"##;
        let with_an_image = r#"<svg><image href="data:image/png;base64,AAAA"/></svg>"#;
        for drawing in [svg, with_an_image] {
            assert_eq!(Schematic::read(drawing).unwrap().svg(), drawing);
        }
    }

    #[test]
    fn the_targets_a_drawing_names_are_told_each_once_in_the_files_order() {
        let svg =
            r#"<svg><rect data-target="Sled"/><text data-target='Sled.position'/><circle data-target="Sled"/></svg>"#;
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

    fn element(name: &str) -> Refused {
        Refused::Element(name.to_owned())
    }

    fn event(attribute: &str) -> Refused {
        Refused::EventAttribute(attribute.to_owned())
    }

    fn outside(reference: &str) -> Refused {
        Refused::OutsideReference(reference.to_owned())
    }

    #[rstest]
    #[case::another_first_element("<html><svg/></html>", Refused::NotADrawing)]
    #[case::a_script("<svg><script>alert(1)</script></svg>", element("script"))]
    #[case::a_script_in_capitals("<svg><SCRIPT/></svg>", element("script"))]
    #[case::a_script_with_a_prefix(
        "<svg><s:script xmlns:s='http://www.w3.org/2000/svg' href='#a'/></svg>",
        element("script")
    )]
    #[case::html_inside("<svg><foreignObject/></svg>", element("foreignobject"))]
    #[case::another_document("<svg><iframe/></svg>", element("iframe"))]
    #[case::an_embedded_file("<svg><embed/></svg>", element("embed"))]
    #[case::an_object("<svg><object/></svg>", element("object"))]
    #[case::an_event_attribute(r#"<svg><rect width="1" OnClick="x()"/></svg>"#, event("OnClick"))]
    #[case::an_event_attribute_of_the_drawing("<svg onload='x()'/>", event("onload"))]
    #[case::an_event_attribute_behind_a_bracket(
        r#"<svg><text data-note="a > b" onclick="x()"/></svg>"#,
        event("onclick")
    )]
    #[case::a_script_as_a_reference(r#"<svg><a href="javascript:alert(1)"/></svg>"#, outside("javascript:alert(1)"))]
    #[case::another_page_as_a_reference(r#"<svg><a href="data:text/html,x"/></svg>"#, outside("data:text/html,x"))]
    #[case::a_reference_to_a_file(r#"<svg><use href=" other.svg"/></svg>"#, outside(" other.svg"))]
    #[case::a_reference_with_a_prefix(
        r#"<svg xmlns:x="http://www.w3.org/1999/xlink"><a x:href="https://example.org/a.svg#b"/></svg>"#,
        outside("https://example.org/a.svg#b")
    )]
    #[case::a_source_elsewhere(r#"<svg><image src="//example.org/a"/></svg>"#, outside("//example.org/a"))]
    #[case::an_entity(r#"<!DOCTYPE svg [ <!ENTITY x "<script/>"> ]><svg>&x;</svg>"#, Refused::Declaration)]
    fn a_file_that_could_run_script_or_bring_in_another_is_refused(#[case] svg: &str, #[case] why: Refused) {
        assert_eq!(Schematic::read(svg), Err(why));
    }

    #[test]
    fn a_file_that_is_not_well_formed_is_refused() {
        for text in ["no drawing at all", "<svg><rect width='1"] {
            assert!(matches!(Schematic::read(text), Err(Refused::NotXml(_))), "{text}");
        }
    }
}
