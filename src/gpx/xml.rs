//! A small XML tree which keeps everything a GPX file holds, including what
//! Trackdoor doesn't understand. Children are shared, so clones are cheap.

use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion, escape::escape};

const VERSION: XmlVersion = XmlVersion::Implicit1_0;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Arc<Element>),
    Text(String),
    CData(String),
    Comment(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn set_attribute(&mut self, name: &str, value: String) {
        match self.attributes.iter_mut().find(|(key, _)| key == name) {
            Some((_, old)) => *old = value,
            None => self.attributes.push((name.into(), value)),
        }
    }

    pub fn elements<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Element> + use<'a> {
        let name = name.to_owned();
        self.children.iter().filter_map(move |node| match node {
            Node::Element(element) if element.name == name => Some(element.as_ref()),
            _ => None,
        })
    }

    /// The position among all children of the `nth` element called `name`.
    pub fn position(&self, name: &str, nth: usize) -> Option<usize> {
        self.children
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(node, Node::Element(e) if e.name == name))
            .nth(nth)
            .map(|(index, _)| index)
    }

    pub fn element_mut(&mut self, name: &str, nth: usize) -> Option<&mut Element> {
        let index = self.position(name, nth)?;
        match &mut self.children[index] {
            Node::Element(element) => Some(Arc::make_mut(element)),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|node| match node {
                Node::Text(text) | Node::CData(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn push_text(&mut self, text: &str) {
        match self.children.last_mut() {
            Some(Node::Text(last)) => last.push_str(text),
            _ => self.children.push(Node::Text(text.into())),
        }
    }

    /// Drops the indentation between elements, which `write` adds again.
    fn strip_indentation(&mut self) {
        let has_elements = self.children.iter().any(|n| matches!(n, Node::Element(_)));
        if has_elements {
            self.children
                .retain(|n| !matches!(n, Node::Text(text) if text.trim().is_empty()));
        }
    }
}

pub fn parse(source: &str) -> Result<Element, String> {
    let mut reader = Reader::from_str(source.trim_start_matches('\u{feff}'));
    let mut open: Vec<Element> = Vec::new();
    let mut root = None;
    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        match event {
            Event::Start(start) => open.push(element(&start)?),
            Event::Empty(start) => close(element(&start)?, &mut open, &mut root),
            Event::End(_) => {
                let mut element = open.pop().ok_or("unexpected closing tag")?;
                element.strip_indentation();
                close(element, &mut open, &mut root);
            }
            Event::Text(text) => {
                if let Some(parent) = open.last_mut() {
                    parent.push_text(&text.xml_content(VERSION));
                }
            }
            Event::GeneralRef(reference) => {
                let character = match reference.resolve_char_ref().map_err(|e| e.to_string())? {
                    Some(character) => character,
                    None => match &*reference.xml_content(VERSION) {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        other => return Err(format!("unknown entity &{other};")),
                    },
                };
                if let Some(parent) = open.last_mut() {
                    parent.push_text(character.encode_utf8(&mut [0; 4]));
                }
            }
            Event::CData(data) => {
                if let Some(parent) = open.last_mut() {
                    let text = data.xml_content(VERSION).into_owned();
                    parent.children.push(Node::CData(text));
                }
            }
            Event::Comment(comment) => {
                if let Some(parent) = open.last_mut() {
                    let text = comment.xml_content(VERSION).into_owned();
                    parent.children.push(Node::Comment(text));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !open.is_empty() {
        return Err("the file ends early".into());
    }
    root.ok_or_else(|| "the file has no XML element".into())
}

fn element(start: &BytesStart) -> Result<Element, String> {
    let mut element = Element::new(start.name().as_ref());
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|e| e.to_string())?;
        let value = attribute
            .normalized_value(VERSION)
            .map_err(|e| e.to_string())?;
        element
            .attributes
            .push((attribute.key.as_ref().to_owned(), value.into_owned()));
    }
    Ok(element)
}

fn close(element: Element, open: &mut [Element], root: &mut Option<Element>) {
    match open.last_mut() {
        Some(parent) => parent.children.push(Node::Element(Arc::new(element))),
        None => *root = Some(element),
    }
}

pub fn write(root: &Element) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    write_element(root, 0, &mut out);
    out.push('\n');
    out
}

fn write_element(element: &Element, depth: usize, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);
    for (key, value) in &element.attributes {
        out.push_str(&format!(" {key}=\"{}\"", escape(value.as_str())));
    }
    if element.children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    // Indentation next to text would become part of the text.
    let indent = !element
        .children
        .iter()
        .any(|n| matches!(n, Node::Text(_) | Node::CData(_)));
    for child in &element.children {
        if indent {
            out.push('\n');
            out.push_str(&"  ".repeat(depth + 1));
        }
        match child {
            Node::Element(child) => write_element(child, depth + 1, out),
            Node::Text(text) => out.push_str(&escape(text.as_str())),
            Node::CData(text) => out.push_str(&format!("<![CDATA[{text}]]>")),
            Node::Comment(text) => out.push_str(&format!("<!--{text}-->")),
        }
    }
    if indent {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push_str(&format!("</{}>", element.name));
}
