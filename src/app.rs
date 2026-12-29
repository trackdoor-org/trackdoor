//! The window: toolbar, list of tracks and the map with its points.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, Pos2, Stroke};

use crate::editor::{Editor, Group};
use crate::gpx::{Document, Line, Named, Position};
use crate::map::MapView;

/// How near the pointer must be to a point or line to hit it, in points.
const REACH: f32 = 9.0;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Select,
    Draw,
    Waypoint,
}

#[derive(Clone, Copy, PartialEq)]
struct Selection {
    line: Line,
    point: Option<usize>,
}

/// What to zoom the map to.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    All,
    Selection,
}

/// Something that would discard unsaved changes.
#[derive(Clone, Copy)]
enum Discard {
    New,
    Open,
    Quit,
}

pub struct App {
    editor: Editor,
    path: Option<PathBuf>,
    map: MapView,
    mode: Mode,
    selection: Option<Selection>,
    dragged: Option<(Line, usize)>,
    /// The positions of every line, as of `cached`.
    lines: Vec<(Line, Vec<Position>)>,
    /// The revision and highlighted line that `lines` and the map show.
    cached: Option<(u64, Option<Line>)>,
    fit: Option<Fit>,
    confirm: Option<Discard>,
    quitting: bool,
    error: Option<String>,
    title: String,
}

impl App {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut app = Self {
            editor: Editor::default(),
            path: None,
            map: MapView::new(),
            mode: Mode::Select,
            selection: None,
            dragged: None,
            lines: Vec::new(),
            cached: None,
            fit: None,
            confirm: None,
            quitting: false,
            error: None,
            title: String::new(),
        };
        if let Some(path) = path {
            app.load(path);
        }
        app
    }

    fn load(&mut self, path: PathBuf) {
        let document = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|source| Document::parse(&source));
        match document {
            Ok(document) => {
                self.editor.load(document);
                self.path = Some(path);
                self.selection = None;
                self.mode = Mode::Select;
                self.fit = Some(Fit::All);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Could not open {}: {e}", path.display())),
        }
    }

    fn discard(&mut self, action: Discard, ctx: &egui::Context, frame: &eframe::Frame) {
        match action {
            Discard::New => {
                self.editor.load(Document::default());
                self.path = None;
                self.selection = None;
                self.mode = Mode::Draw;
            }
            Discard::Open => {
                if let Some(path) = dialog(frame).pick_file() {
                    self.load(path);
                }
            }
            Discard::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Runs `action`, after asking if it would lose changes.
    fn request(&mut self, action: Discard, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.editor.is_modified() {
            self.confirm = Some(action);
        } else {
            self.discard(action, ctx, frame);
        }
    }

    /// Returns whether the document was saved.
    fn save(&mut self, choose: bool, frame: &eframe::Frame) -> bool {
        let path = match self.path.clone().filter(|_| !choose) {
            Some(path) => path,
            None => {
                let name = self
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .map_or_else(|| "track.gpx".into(), |n| n.to_string_lossy());
                let Some(mut path) = dialog(frame).set_file_name(name).save_file() else {
                    return false;
                };
                if path.extension().is_none() {
                    path.set_extension("gpx");
                }
                path
            }
        };
        match write(&path, &self.editor.document().to_xml()) {
            Ok(()) => {
                self.path = Some(path);
                self.editor.mark_saved();
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(format!("Could not save {}: {e}", path.display()));
                false
            }
        }
    }

    fn delete_selected(&mut self) {
        let Some(Selection { line, point }) = self.selection else {
            return;
        };
        match point {
            Some(index) => {
                self.editor.edit(None, |d| d.remove_point(line, index));
                self.refresh();
                let left = self.positions(line).len();
                let point = (left > 0).then(|| index.saturating_sub(1));
                self.selection = Some(Selection { line, point });
            }
            None if line != Line::Waypoints => {
                self.editor.edit(None, |d| d.remove_line(line));
                self.selection = None;
            }
            None => {}
        }
    }

    fn new_track(&mut self) {
        let line = self.editor.edit(None, Document::add_track);
        self.selection = Some(Selection { line, point: None });
        self.mode = Mode::Draw;
    }

    fn shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let pressed = |modifiers, key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        let command = Modifiers::COMMAND;
        let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
        // The shortcuts with Shift come first, as egui matches them loosely.
        if pressed(shifted, Key::S) {
            self.save(true, frame);
        }
        if pressed(command, Key::S) {
            self.save(false, frame);
        }
        if pressed(command, Key::O) {
            self.request(Discard::Open, ctx, frame);
        }
        if pressed(command, Key::N) {
            self.request(Discard::New, ctx, frame);
        }
        if ctx.text_edit_focused() {
            return;
        }
        if pressed(shifted, Key::Z) || pressed(command, Key::Y) {
            self.editor.redo();
        }
        if pressed(command, Key::Z) {
            self.editor.undo();
        }
        if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            self.delete_selected();
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            if self.mode == Mode::Select {
                self.selection = None;
            }
            self.mode = Mode::Select;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button("New").clicked() {
                self.request(Discard::New, &ctx, frame);
            }
            if ui.button("Open…").clicked() {
                self.request(Discard::Open, &ctx, frame);
            }
            if ui.button("Save").clicked() {
                self.save(false, frame);
            }
            if ui.button("Save as…").clicked() {
                self.save(true, frame);
            }
            ui.separator();
            let undo = egui::Button::new("Undo");
            if ui.add_enabled(self.editor.can_undo(), undo).clicked() {
                self.editor.undo();
            }
            let redo = egui::Button::new("Redo");
            if ui.add_enabled(self.editor.can_redo(), redo).clicked() {
                self.editor.redo();
            }
            ui.separator();
            ui.selectable_value(&mut self.mode, Mode::Select, "Select")
                .on_hover_text("Drag points. Double-click a line to insert a point.");
            ui.selectable_value(&mut self.mode, Mode::Draw, "Draw")
                .on_hover_text("Click to add points to the selected line.");
            ui.selectable_value(&mut self.mode, Mode::Waypoint, "Waypoint")
                .on_hover_text("Click to add a waypoint.");
            ui.separator();
            if ui.button("Zoom to fit").clicked() {
                self.fit = Some(Fit::All);
            }
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if ui.button("Add track").clicked() {
            self.new_track();
        }
        ui.separator();
        self.details(ui);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let document = self.editor.document();
                let mut entries = Vec::new();
                for track in 0..document.track_count() {
                    let name = label(document.name(Named::Track(track)), "Track", track);
                    let segments = document.segment_count(track);
                    for segment in 0..segments {
                        let text = match segments {
                            1 => name.clone(),
                            _ => format!("{name} · segment {}", segment + 1),
                        };
                        entries.push((Line::Segment(track, segment), None, text));
                    }
                }
                for route in 0..document.route_count() {
                    let name = label(document.name(Named::Route(route)), "Route", route);
                    entries.push((Line::Route(route), None, name));
                }
                for index in 0..document.positions(Line::Waypoints).len() {
                    let name = label(document.name(Named::Waypoint(index)), "Waypoint", index);
                    entries.push((Line::Waypoints, Some(index), name));
                }
                for (line, point, text) in entries {
                    let selected = self.selection.is_some_and(|s| {
                        s.line == line && (line != Line::Waypoints || s.point == point)
                    });
                    if ui.selectable_label(selected, text).clicked() {
                        self.selection = Some(Selection { line, point });
                        self.fit = Some(Fit::Selection);
                    }
                }
            });
    }

    /// Fields for the selected line and point.
    fn details(&mut self, ui: &mut egui::Ui) {
        let Some(Selection { line, point }) = self.selection else {
            return;
        };
        let named = match (line, point) {
            (Line::Segment(track, _), _) => Some(Named::Track(track)),
            (Line::Route(route), _) => Some(Named::Route(route)),
            (Line::Waypoints, point) => point.map(Named::Waypoint),
        };
        if let Some(named) = named {
            let mut name = self.editor.document().name(named);
            ui.label("Name");
            let field = ui.text_edit_singleline(&mut name);
            if field.changed() {
                let group = Some(Group::Name(named));
                self.editor.edit(group, |d| d.set_name(named, &name));
            }
            if field.lost_focus() {
                self.editor.end_group();
            }
        }
        if let Some(index) = point {
            let document = self.editor.document();
            let elevation = document
                .point_field(line, index, "ele")
                .and_then(|e| e.trim().parse::<f64>().ok());
            let time = document.point_field(line, index, "time");
            let position = self.positions(line).get(index).copied();
            if let Some([lon, lat]) = position {
                ui.label(format!("Point {}: {lat:.5}, {lon:.5}", index + 1));
            }
            if let Some(time) = time {
                ui.label(format!("Time: {time}"));
            }
            let mut value = elevation.unwrap_or_default();
            let changed = ui
                .horizontal(|ui| {
                    ui.label("Elevation");
                    let mut drag = egui::DragValue::new(&mut value).suffix(" m");
                    if elevation.is_none() {
                        drag = drag.custom_formatter(|_, _| "none".into()).suffix("");
                    }
                    let field = ui.add(drag);
                    if field.drag_stopped() || field.lost_focus() {
                        self.editor.end_group();
                    }
                    field.changed()
                })
                .inner;
            if changed {
                let group = Some(Group::Elevation(line, index));
                self.editor
                    .edit(group, |d| d.set_elevation(line, index, Some(value)));
            }
        }
        if point.is_some() && ui.button("Delete point").clicked() {
            self.delete_selected();
        }
        if line != Line::Waypoints && ui.button("Delete line").clicked() {
            self.selection = Some(Selection { line, point: None });
            self.delete_selected();
        }
        ui.separator();
    }

    /// Brings the cached positions and the map up to date.
    fn refresh(&mut self) {
        // Undo and deletions can leave the selection pointing at nothing.
        if let Some(selection) = &mut self.selection {
            let document = self.editor.document();
            if !document.lines().contains(&selection.line) {
                self.selection = None;
            } else if let Some(index) = selection.point
                && index >= document.positions(selection.line).len()
            {
                selection.point = None;
            }
        }
        let highlighted = self.selection.map(|s| s.line);
        let key = (self.editor.revision(), highlighted);
        if self.cached == Some(key) {
            return;
        }
        let document = self.editor.document();
        let lines = document.lines().into_iter();
        self.lines = lines.map(|l| (l, document.positions(l))).collect();
        self.map.set_lines(
            self.lines
                .iter()
                .filter(|(line, _)| *line != Line::Waypoints)
                .map(|(line, positions)| (positions.as_slice(), highlighted == Some(*line))),
        );
        self.cached = Some(key);
    }

    fn selected_point(&self) -> Option<(Line, usize)> {
        self.selection.and_then(|s| Some((s.line, s.point?)))
    }

    fn positions(&self, line: Line) -> &[Position] {
        let found = self.lines.iter().find(|(l, _)| *l == line);
        found.map_or(&[], |(_, positions)| positions)
    }

    fn point_at(&self, pointer: Pos2) -> Option<(Line, usize)> {
        let projection = self.map.projection;
        self.lines
            .iter()
            .flat_map(|(line, positions)| {
                positions.iter().enumerate().map(move |(index, &at)| {
                    let distance = projection.to_screen(at).distance(pointer);
                    (distance, *line, index)
                })
            })
            .filter(|(distance, ..)| *distance <= REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, line, index)| (line, index))
    }

    /// The line under the pointer, and where in it a new point would go.
    fn line_at(&self, pointer: Pos2) -> Option<(Line, usize)> {
        let projection = self.map.projection;
        self.lines
            .iter()
            .filter(|(line, _)| *line != Line::Waypoints)
            .flat_map(|(line, positions)| {
                positions.windows(2).enumerate().map(move |(index, pair)| {
                    let [a, b] = [pair[0], pair[1]].map(|at| projection.to_screen(at));
                    (distance_to_segment(pointer, a, b), *line, index + 1)
                })
            })
            .filter(|(distance, ..)| *distance <= REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, line, index)| (line, index))
    }

    fn clicked(&mut self, pointer: Pos2, double: bool) {
        let projection = self.map.projection;
        let position = projection.to_position(pointer);
        // The second click of a double-click shouldn't add a point twice.
        let repeated = double
            && self.mode != Mode::Select
            && self
                .point_at(pointer)
                .is_some_and(|hit| Some(hit) == self.selected_point());
        if repeated {
            return;
        }
        match self.mode {
            Mode::Select => {
                if let Some((line, index)) = self.point_at(pointer) {
                    self.selection = Some(Selection {
                        line,
                        point: Some(index),
                    });
                } else if let Some((line, index)) = self.line_at(pointer) {
                    if double {
                        self.editor
                            .edit(None, |d| d.insert_point(line, index, position));
                    }
                    let point = double.then_some(index);
                    self.selection = Some(Selection { line, point });
                } else {
                    self.selection = None;
                }
            }
            Mode::Draw => {
                let target = self.selection.map(|s| s.line);
                let target = target.filter(|line| *line != Line::Waypoints);
                let (line, index) = self.editor.edit(None, |document| {
                    let line = target.unwrap_or_else(|| document.add_track());
                    let index = document.positions(line).len();
                    document.insert_point(line, index, position);
                    (line, index)
                });
                self.selection = Some(Selection {
                    line,
                    point: Some(index),
                });
            }
            Mode::Waypoint => {
                let index = self.editor.document().positions(Line::Waypoints).len();
                self.editor.edit(None, |d| {
                    d.insert_point(Line::Waypoints, index, position);
                });
                self.selection = Some(Selection {
                    line: Line::Waypoints,
                    point: Some(index),
                });
            }
        }
    }

    fn map_panel(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let response = self.map.show(ui, frame);
        let rect = response.rect;

        if let Some(fit) = self.fit.take() {
            let selection = self.selection.filter(|_| fit == Fit::Selection);
            let positions = self.lines.iter().flat_map(|(line, positions)| {
                let positions = positions.iter().enumerate();
                positions.filter_map(move |(index, &at)| {
                    let wanted = selection.is_none_or(|s| {
                        s.line == *line
                            && (*line != Line::Waypoints || s.point.is_none_or(|p| p == index))
                    });
                    wanted.then_some(at)
                })
            });
            self.map.projection.fit(positions);
            ui.ctx().request_repaint();
        }

        if response.drag_started_by(egui::PointerButton::Primary) && self.mode == Mode::Select {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.dragged = origin.and_then(|at| self.point_at(at));
            if let Some((line, index)) = self.dragged {
                self.selection = Some(Selection {
                    line,
                    point: Some(index),
                });
            }
        }
        if response.dragged() {
            match (self.dragged, response.interact_pointer_pos()) {
                (Some(_), _) if response.drag_delta() == egui::Vec2::ZERO => {}
                (Some((line, index)), Some(pointer)) => {
                    let position = self.map.projection.to_position(pointer);
                    let group = Some(Group::Drag(line, index));
                    self.editor
                        .edit(group, |d| d.move_point(line, index, position));
                }
                _ => self.map.projection.pan(response.drag_delta()),
            }
            ui.ctx().request_repaint();
        }
        if response.drag_stopped() {
            self.dragged = None;
            self.editor.end_group();
        }
        if response.clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.clicked(pointer, response.double_clicked());
            ui.ctx().request_repaint();
        }

        self.refresh();
        self.draw_points(&ui.painter_at(rect));

        let attribution = self.map.attribution();
        if !attribution.is_empty() {
            let painter = ui.painter_at(rect);
            let font = egui::FontId::proportional(11.0);
            let galley = painter.layout_no_wrap(attribution, font, Color32::BLACK);
            let at = rect.right_bottom() - galley.size() - egui::vec2(6.0, 4.0);
            let background = egui::Rect::from_min_size(at, galley.size()).expand(3.0);
            painter.rect_filled(background, 2.0, Color32::from_white_alpha(200));
            painter.galley(at, galley, Color32::BLACK);
        }
    }

    fn draw_points(&self, painter: &egui::Painter) {
        let projection = self.map.projection;
        let visible = projection.rect.expand(REACH);
        let selected_line = self.selection.map(|s| s.line);
        let outline = Stroke::new(2.0, Color32::from_rgb(0xe8, 0x59, 0x0c));
        for (line, positions) in &self.lines {
            if *line == Line::Waypoints {
                for (index, &at) in positions.iter().enumerate() {
                    let at = projection.to_screen(at);
                    if !visible.contains(at) {
                        continue;
                    }
                    painter.circle(
                        at,
                        6.0,
                        Color32::from_rgb(0x2b, 0x8a, 0x3e),
                        (2.0, Color32::WHITE),
                    );
                    let name = self.editor.document().name(Named::Waypoint(index));
                    painter.text(
                        at + egui::vec2(9.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        name,
                        egui::FontId::proportional(13.0),
                        Color32::BLACK,
                    );
                }
            } else if selected_line == Some(*line) {
                // Points closer together than this are left out until zoomed in.
                let mut last: Option<Pos2> = None;
                for &at in positions {
                    let at = projection.to_screen(at);
                    if visible.contains(at) && last.is_none_or(|last| last.distance(at) >= 8.0) {
                        painter.circle(at, 3.5, Color32::WHITE, outline);
                        last = Some(at);
                    }
                }
            }
        }
        if let Some(Selection {
            line,
            point: Some(index),
        }) = self.selection
            && let Some(&at) = self.positions(line).get(index)
        {
            painter.circle(
                projection.to_screen(at),
                7.0,
                outline.color,
                (2.0, Color32::WHITE),
            );
        }
    }

    fn confirmation(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(action) = self.confirm else {
            return;
        };
        egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.label("Save the changes to this file?");
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.confirm = None;
                    if self.save(false, frame) {
                        self.discard(action, ctx, frame);
                    }
                }
                if ui.button("Discard").clicked() {
                    self.confirm = None;
                    self.discard(action, ctx, frame);
                }
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
            });
        });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| "Untitled".into(), |n| n.to_string_lossy());
        let mark = if self.editor.is_modified() { "*" } else { "" };
        let title = format!("{name}{mark} — Trackdoor");
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested())
            && self.editor.is_modified()
            && !self.quitting
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Discard::Quit);
        }
        if self.confirm.is_none() {
            self.shortcuts(&ctx, frame);
        }

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui, frame));
        if let Some(error) = self.error.clone().or_else(|| self.map.failure()) {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.colored_label(ui.visuals().error_fg_color, error);
            });
        }
        self.refresh();
        egui::Panel::left("sidebar")
            .default_size(220.0)
            .show(ui, |ui| self.sidebar(ui));
        self.refresh();
        egui::CentralPanel::no_frame().show(ui, |ui| self.map_panel(ui, frame));

        self.confirmation(&ctx, frame);
        self.update_title(&ctx);
    }
}

fn dialog(frame: &eframe::Frame) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter("GPX", &["gpx", "GPX"])
        .set_parent(frame)
}

/// Writes through a temporary file, so that a failure leaves the old one.
fn write(path: &Path, contents: &str) -> std::io::Result<()> {
    // Writes to the target of a symlink rather than replacing the link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    std::fs::write(&temporary, contents)?;
    std::fs::rename(&temporary, &path)
}

fn label(name: String, kind: &str, index: usize) -> String {
    if name.is_empty() {
        format!("{kind} {}", index + 1)
    } else {
        name
    }
}

fn distance_to_segment(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((point - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0);
    let t = if t.is_finite() { t } else { 0.0 };
    point.distance(a + ab * t)
}
