// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editor;
mod gpx;
mod map;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(Into::into);
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id("trackdoor")
            .with_inner_size([1200.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Trackdoor",
        options,
        Box::new(|_| Ok(Box::new(app::App::new(path)))),
    )
}
