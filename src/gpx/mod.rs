//! GPX documents. The XML tree is the document, so saving keeps whatever
//! Trackdoor doesn't edit, such as extensions.

mod xml;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use xml::{Element, Node};

/// Longitude and latitude in degrees.
pub type Position = [f64; 2];

/// An ordered list of points in a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// All waypoints of the document, which aren't connected.
    Waypoints,
    Route(usize),
    /// A segment of a track.
    Segment(usize, usize),
}

/// What can have a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Waypoint(usize),
    Route(usize),
    Track(usize),
}

#[derive(Clone, Debug)]
pub struct Document {
    root: Element,
    /// The namespace prefix of the GPX elements, mostly empty.
    prefix: String,
}

impl Default for Document {
    fn default() -> Self {
        let mut root = Element::new("gpx");
        root.set_attribute("version", "1.1".into());
        root.set_attribute("creator", "Trackdoor".into());
        root.set_attribute("xmlns", "http://www.topografix.com/GPX/1/1".into());
        Self {
            root,
            prefix: String::new(),
        }
    }
}

impl Document {
    pub fn parse(source: &str) -> Result<Self, String> {
        let root = xml::parse(source)?;
        let prefix = match root.name.split_once(':') {
            Some((prefix, "gpx")) => format!("{prefix}:"),
            None if root.name == "gpx" => String::new(),
            _ => return Err("this is not a GPX file".into()),
        };
        let document = Self { root, prefix };
        for line in document.lines() {
            for (index, point) in document.elements(line).enumerate() {
                if position_of(point).is_none() {
                    return Err(format!(
                        "point {} of {line:?} has no valid position",
                        index + 1
                    ));
                }
            }
        }
        Ok(document)
    }

    pub fn to_xml(&self) -> String {
        xml::write(&self.root)
    }

    fn tag(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }

    fn count(&self, parent: &Element, name: &str) -> usize {
        parent.elements(&self.tag(name)).count()
    }

    pub fn track_count(&self) -> usize {
        self.count(&self.root, "trk")
    }

    pub fn route_count(&self) -> usize {
        self.count(&self.root, "rte")
    }

    pub fn segment_count(&self, track: usize) -> usize {
        let name = self.tag("trk");
        let track = self.root.elements(&name).nth(track);
        track.map_or(0, |track| self.count(track, "trkseg"))
    }

    /// Every line of the document, the waypoints first.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = vec![Line::Waypoints];
        lines.extend((0..self.route_count()).map(Line::Route));
        for track in 0..self.track_count() {
            lines.extend((0..self.segment_count(track)).map(|s| Line::Segment(track, s)));
        }
        lines
    }

    fn container(&self, line: Line) -> Option<&Element> {
        match line {
            Line::Waypoints => Some(&self.root),
            Line::Route(route) => self.root.elements(&self.tag("rte")).nth(route),
            Line::Segment(track, segment) => {
                let track = self.root.elements(&self.tag("trk")).nth(track)?;
                track.elements(&self.tag("trkseg")).nth(segment)
            }
        }
    }

    fn container_mut(&mut self, line: Line) -> Option<&mut Element> {
        let (route, track, segment) = (self.tag("rte"), self.tag("trk"), self.tag("trkseg"));
        match line {
            Line::Waypoints => Some(&mut self.root),
            Line::Route(nth) => self.root.element_mut(&route, nth),
            Line::Segment(t, s) => self.root.element_mut(&track, t)?.element_mut(&segment, s),
        }
    }

    fn point_tag(&self, line: Line) -> String {
        self.tag(match line {
            Line::Waypoints => "wpt",
            Line::Route(_) => "rtept",
            Line::Segment(..) => "trkpt",
        })
    }

    fn elements(&self, line: Line) -> impl Iterator<Item = &Element> {
        let name = self.point_tag(line);
        self.container(line)
            .into_iter()
            .flat_map(|container| &container.children)
            .filter_map(move |node| match node {
                Node::Element(element) if element.name == name => Some(element.as_ref()),
                _ => None,
            })
    }

    pub fn positions(&self, line: Line) -> Vec<Position> {
        self.elements(line).filter_map(position_of).collect()
    }

    fn point_mut(&mut self, line: Line, index: usize) -> Option<&mut Element> {
        let name = self.point_tag(line);
        self.container_mut(line)?.element_mut(&name, index)
    }

    /// The text of a point's child element, such as `ele` or `time`.
    pub fn point_field(&self, line: Line, index: usize, field: &str) -> Option<String> {
        let point = self.elements(line).nth(index)?;
        point.elements(&self.tag(field)).next().map(Element::text)
    }

    pub fn move_point(&mut self, line: Line, index: usize, position: Position) {
        if let Some(point) = self.point_mut(line, index) {
            set_position(point, position);
        }
    }

    /// Inserts a point before `index`, or appends it if `index` is the length.
    pub fn insert_point(&mut self, line: Line, index: usize, position: Position) {
        let name = self.point_tag(line);
        let mut point = Element::new(name.clone());
        set_position(&mut point, position);
        let node = Node::Element(Arc::new(point));
        if line == Line::Waypoints && self.root.position(&name, index).is_none() {
            return self.insert_root_child(node);
        }
        let Some(container) = self.container_mut(line) else {
            return;
        };
        let at = container.position(&name, index).unwrap_or_else(|| {
            let count = container.elements(&name).count();
            match count.checked_sub(1) {
                Some(last) => container.position(&name, last).map_or(0, |i| i + 1),
                // `extensions` comes after the points of a segment or route.
                None => container
                    .children
                    .iter()
                    .position(|n| matches!(n, Node::Element(e) if e.name.ends_with("extensions")))
                    .unwrap_or(container.children.len()),
            }
        });
        container.children.insert(at, node);
    }

    pub fn remove_point(&mut self, line: Line, index: usize) {
        let name = self.point_tag(line);
        if let Some(container) = self.container_mut(line)
            && let Some(at) = container.position(&name, index)
        {
            container.children.remove(at);
        }
    }

    /// Sets the elevation in meters, or removes it.
    pub fn set_elevation(&mut self, line: Line, index: usize, elevation: Option<f64>) {
        let name = self.tag("ele");
        if let Some(point) = self.point_mut(line, index) {
            // The schema wants `ele` first.
            set_child(point, &name, elevation.map(|e| e.to_string()), |_| 0);
        }
    }

    fn named_tag(&self, target: Named) -> (String, usize) {
        match target {
            Named::Waypoint(nth) => (self.tag("wpt"), nth),
            Named::Route(nth) => (self.tag("rte"), nth),
            Named::Track(nth) => (self.tag("trk"), nth),
        }
    }

    pub fn name(&self, target: Named) -> String {
        let (tag, nth) = self.named_tag(target);
        let element = self.root.elements(&tag).nth(nth);
        element
            .and_then(|e| e.elements(&self.tag("name")).next())
            .map(Element::text)
            .unwrap_or_default()
    }

    pub fn set_name(&mut self, target: Named, value: &str) {
        let (tag, nth) = self.named_tag(target);
        let name = self.tag("name");
        let before = ["ele", "time", "magvar", "geoidheight"].map(|n| self.tag(n));
        if let Some(element) = self.root.element_mut(&tag, nth) {
            let value = (!value.is_empty()).then(|| value.to_owned());
            set_child(element, &name, value, |children| {
                children
                    .iter()
                    .rposition(|n| matches!(n, Node::Element(e) if before.contains(&e.name)))
                    .map_or(0, |i| i + 1)
            });
        }
    }

    /// Adds an empty track and returns its segment.
    pub fn add_track(&mut self) -> Line {
        let mut track = Element::new(self.tag("trk"));
        let segment = Element::new(self.tag("trkseg"));
        track.children.push(Node::Element(Arc::new(segment)));
        self.insert_root_child(Node::Element(Arc::new(track)));
        Line::Segment(self.track_count() - 1, 0)
    }

    pub fn remove_track(&mut self, track: usize) {
        let name = self.tag("trk");
        if let Some(at) = self.root.position(&name, track) {
            self.root.children.remove(at);
        }
    }

    /// Removes a route or a track segment. Removing a track's only segment
    /// removes the track.
    pub fn remove_line(&mut self, line: Line) {
        match line {
            Line::Waypoints => {}
            Line::Route(route) => {
                let name = self.tag("rte");
                if let Some(at) = self.root.position(&name, route) {
                    self.root.children.remove(at);
                }
            }
            Line::Segment(track, segment) => {
                if self.segment_count(track) <= 1 {
                    return self.remove_track(track);
                }
                let (trk, trkseg) = (self.tag("trk"), self.tag("trkseg"));
                if let Some(track) = self.root.element_mut(&trk, track)
                    && let Some(at) = track.position(&trkseg, segment)
                {
                    track.children.remove(at);
                }
            }
        }
    }

    /// Inserts a child of the root in the order of the GPX schema.
    fn insert_root_child(&mut self, node: Node) {
        let order = ["metadata", "wpt", "rte", "trk", "extensions"].map(|n| self.tag(n));
        let rank = |node: &Node| match node {
            Node::Element(e) => order.iter().position(|name| *name == e.name),
            _ => None,
        };
        let new = rank(&node);
        let at = self
            .root
            .children
            .iter()
            .position(|child| rank(child).is_some_and(|r| Some(r) > new))
            .unwrap_or(self.root.children.len());
        self.root.children.insert(at, node);
    }
}

fn position_of(point: &Element) -> Option<Position> {
    let number = |name| point.attribute(name)?.trim().parse::<f64>().ok();
    let (lon, lat) = (number("lon")?, number("lat")?);
    ((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)).then_some([lon, lat])
}

fn set_position(point: &mut Element, [lon, lat]: Position) {
    // Seven decimals are about a centimeter.
    point.set_attribute("lat", format!("{lat:.7}"));
    point.set_attribute("lon", format!("{lon:.7}"));
}

/// Sets the text of the child called `name`, or removes the child. A new child
/// goes where `at` says.
fn set_child(
    parent: &mut Element,
    name: &str,
    value: Option<String>,
    at: impl FnOnce(&[Node]) -> usize,
) {
    match (value, parent.position(name, 0)) {
        (Some(value), Some(_)) => {
            if let Some(child) = parent.element_mut(name, 0) {
                child.children = vec![Node::Text(value)];
            }
        }
        (Some(value), None) => {
            let mut child = Element::new(name);
            child.children.push(Node::Text(value));
            let index = at(&parent.children);
            parent
                .children
                .insert(index, Node::Element(Arc::new(child)));
        }
        (None, Some(index)) => {
            parent.children.remove(index);
        }
        (None, None) => {}
    }
}
