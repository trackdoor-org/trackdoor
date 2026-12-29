//! The map and its camera.
//!
//! Trackdoor moves the camera itself, with the map's own gestures turned off,
//! so that it knows where every point is on screen in every frame. The map
//! stays flat and north up.

use std::f64::consts::PI;

use eframe::egui::{self, Pos2, Rect, Vec2};
use maplibre_egui::EguiMap;
use maplibre_egui::model::{Camera, Content, Inputs, Options};
use serde_json::{Value, json};

use crate::gpx::Position;

const STYLE: &str = "https://tiles.openfreemap.org/styles/liberty";
const MIN_ZOOM: f64 = 1.0;
const MAX_ZOOM: f64 = 20.0;
const MAX_LATITUDE: f64 = 85.0;

/// Converts between positions and points on screen, in Web Mercator.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub center: Position,
    pub zoom: f64,
    pub rect: Rect,
}

impl Projection {
    /// The width of the whole world in points.
    fn world(&self) -> f64 {
        512.0 * self.zoom.exp2()
    }

    pub fn to_screen(self, position: Position) -> Pos2 {
        let ([x, y], [cx, cy]) = (mercator(position), mercator(self.center));
        // The copy of the world nearest to the center.
        let dx = (x - cx + 0.5).rem_euclid(1.0) - 0.5;
        let offset = egui::vec2((dx * self.world()) as f32, ((y - cy) * self.world()) as f32);
        self.rect.center() + offset
    }

    pub fn to_position(self, point: Pos2) -> Position {
        let offset = point - self.rect.center();
        let [cx, cy] = mercator(self.center);
        geographic([
            cx + f64::from(offset.x) / self.world(),
            cy + f64::from(offset.y) / self.world(),
        ])
    }

    pub fn pan(&mut self, delta: Vec2) {
        let [lon, lat] = self.to_position(self.rect.center() - delta);
        self.center = [lon, lat.clamp(-MAX_LATITUDE, MAX_LATITUDE)];
    }

    /// Zooms by `levels` while the place under `anchor` stays there.
    pub fn zoom_about(&mut self, anchor: Pos2, levels: f64) {
        let place = self.to_position(anchor);
        self.zoom = (self.zoom + levels).clamp(MIN_ZOOM, MAX_ZOOM);
        let moved = self.to_screen(place);
        self.pan(anchor - moved);
    }

    /// Shows all of `positions`.
    pub fn fit(&mut self, positions: impl IntoIterator<Item = Position>) {
        let mut min = [f64::MAX; 2];
        let mut max = [f64::MIN; 2];
        for position in positions {
            for (axis, value) in mercator(position).into_iter().enumerate() {
                min[axis] = min[axis].min(value);
                max[axis] = max[axis].max(value);
            }
        }
        if min[0] > max[0] {
            return;
        }
        self.center = geographic([(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0]);
        let room = (self.rect.size() - Vec2::splat(80.0)).max(Vec2::splat(1.0));
        let scale = (f64::from(room.x) / (max[0] - min[0]).max(1e-9))
            .min(f64::from(room.y) / (max[1] - min[1]).max(1e-9));
        self.zoom = (scale / 512.0).log2().clamp(MIN_ZOOM, 16.0);
    }
}

/// From 0 to 1, east and south.
fn mercator([lon, lat]: Position) -> [f64; 2] {
    let lat = lat.clamp(-89.9, 89.9).to_radians();
    [(lon + 180.0) / 360.0, (1.0 - lat.tan().asinh() / PI) / 2.0]
}

fn geographic([x, y]: [f64; 2]) -> Position {
    let lon = x.rem_euclid(1.0) * 360.0 - 180.0;
    let lat = (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    [lon, lat]
}

pub struct MapView {
    map: EguiMap,
    pub projection: Projection,
}

impl MapView {
    pub fn new() -> Self {
        let projection = Projection {
            center: [8.54, 47.37],
            zoom: 5.0,
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)),
        };
        let inputs = Inputs {
            style: STYLE.into(),
            camera: camera(&projection),
            content: Content::default(),
            options: Options {
                interactive: Some(false),
                max_zoom: Some(MAX_ZOOM),
                ..Options::default()
            },
            events: Vec::new(),
        };
        Self {
            map: EguiMap::new(inputs),
            projection,
        }
    }

    /// Draws `lines` on the map, the selected ones highlighted.
    pub fn set_lines<'a>(&mut self, lines: impl Iterator<Item = (&'a [Position], bool)>) {
        let features: Vec<Value> = lines
            .filter(|(positions, _)| positions.len() > 1)
            .map(|(positions, selected)| {
                json!({
                    "type": "Feature",
                    "properties": { "selected": selected },
                    "geometry": { "type": "LineString", "coordinates": positions },
                })
            })
            .collect();
        let source = json!({
            "type": "geojson",
            "data": { "type": "FeatureCollection", "features": features },
        });
        let layer = json!({
            "id": "tracks",
            "type": "line",
            "source": "tracks",
            "layout": { "line-join": "round", "line-cap": "round" },
            "paint": {
                "line-color": ["case", ["get", "selected"], "#e8590c", "#1c4ed8"],
                "line-width": 4,
            },
        });
        let mut inputs = self.map.inputs().clone();
        inputs.content.sources = vec![("tracks".into(), source)];
        inputs.content.layers = vec![maplibre_egui::model::Layer {
            id: "tracks".into(),
            placement: Default::default(),
            json: layer,
        }];
        self.map.set_inputs(inputs);
    }

    /// Draws the map in the rest of `ui` and zooms it. Panning is up to the
    /// caller, which knows whether a drag moves a point instead.
    pub fn show(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) -> egui::Response {
        self.projection.rect = ui.available_rect_before_wrap();
        let camera = camera(&self.projection);
        if self.map.inputs().camera != camera {
            let mut inputs = self.map.inputs().clone();
            inputs.camera = camera;
            self.map.set_inputs(inputs);
        }
        let state = frame.wgpu_render_state().expect("eframe renders with wgpu");
        let response = self.map.show(ui, state);
        if let Some(pointer) = response.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let levels = f64::from(scroll) / 200.0 + f64::from(pinch).log2();
            if levels != 0.0 {
                self.projection.zoom_about(pointer, levels);
                ui.ctx().request_repaint();
            }
        }
        response
    }

    pub fn attribution(&self) -> String {
        self.map
            .record()
            .map_or_else(String::new, |r| r.attribution.clone())
    }

    pub fn failure(&self) -> Option<String> {
        let refused = self.map.error().map(str::to_owned);
        refused.or_else(|| self.map.record().and_then(|r| r.failure.clone()))
    }
}

fn camera(projection: &Projection) -> Camera {
    Camera {
        center: projection.center,
        zoom: projection.zoom,
        bearing: 0.0,
        pitch: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projection() -> Projection {
        Projection {
            center: [8.54, 47.37],
            zoom: 12.0,
            rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(784.0, 584.0)),
        }
    }

    #[test]
    fn matches_the_bounds_the_map_reports() {
        // Taken from the map's record for this camera and size.
        let p = projection();
        let [west, north] = p.to_position(p.rect.left_top());
        assert!((west - 8.47270874089256).abs() < 1e-6);
        assert!((north - 47.40393687970653).abs() < 1e-6);
    }

    #[test]
    fn zooming_keeps_the_anchor_in_place() {
        let mut p = projection();
        let anchor = egui::pos2(100.0, 50.0);
        let place = p.to_position(anchor);
        p.zoom_about(anchor, 2.0);
        assert!(p.to_screen(place).distance(anchor) < 0.01);
    }

    #[test]
    fn fitting_shows_every_position() {
        let mut p = projection();
        let positions = [[-10.0, 30.0], [20.0, 60.0]];
        p.fit(positions);
        assert!(positions.iter().all(|&at| p.rect.contains(p.to_screen(at))));
    }
}
