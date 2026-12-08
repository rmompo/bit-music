// On Windows release builds, don't open a console window behind the GUI.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod arrangement;
mod chrome;
mod config;
mod dialogs;
mod errors;
mod i18n;
mod layout;
mod fatal;
mod fmt;
mod grid;
mod honeycomb;
mod loader;
mod palette;
mod panels;
mod screenshot;
mod splash;
mod startup_log;
mod transport;
mod view;
mod widgets;

use std::path::PathBuf;

use eframe::egui;

fn main() {
    fatal::install_panic_hook();
    if let Err(err) = run() {
        fatal::report(&fatal::startup_error_text(&err.to_string()));
        std::process::exit(1);
    }
}

/// The application icon (Phosphor's `file-audio`), for the window and the
/// taskbar. Made by `scripts/gen-app-icon.py`.
fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!("../../assets/icon-128.rgba").to_vec(),
        width: 128,
        height: 128,
    }
}

fn run() -> eframe::Result {
    // Optional first argument: a .bm1 to open at startup.
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    startup_log::start();
    match &initial {
        Some(path) => startup_log::note(format_args!("start, opening {}", path.display())),
        None => startup_log::note("start, no file"),
    }

    // Open the window the way it was left (see bm-gui.json).
    let config_path = config::Config::default_path();
    let config = config_path
        .as_deref()
        .map(|p| config::Config::load_or_create(p).0)
        .unwrap_or_else(|| config::Config::default().with_defaults());
    let window = config.window();

    // Up while the window and the graphics device are created, and the file
    // given on the command line is loaded.
    i18n::set_language(config.language());
    splash::show(dialogs::PRODUCT, i18n::t("splash.loading"));
    startup_log::note("splash shown; creating the window and the graphics device");

    // Not maximized here: that would show the window right away, empty and
    // unresponsive, before anything can be drawn in it.
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(dialogs::PRODUCT)
        .with_icon(std::sync::Arc::new(app_icon()))
        .with_inner_size([window.width as f32, window.height as f32])
        .with_min_inner_size([640.0, 420.0]);
    if let Some((x, y)) = window.position {
        viewport = viewport.with_position([x as f32, y as f32]);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native(
        dialogs::PRODUCT,
        options,
        Box::new(move |cc| {
            splash::cover(cc);
            startup_log::note("window and graphics ready");
            if let Some(graphics) = &cc.wgpu_render_state {
                startup_log::note(format_args!("graphics adapter: {:?}", graphics.adapter.get_info()));
            }
            let mut app = app::PlayerApp::new(&cc.egui_ctx, initial, config_path);
            app.finish_startup(window.maximized);
            startup_log::note("application ready");
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_icon_is_a_128_square_of_rgba_pixels() {
        let icon = app_icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        // The corners are transparent (rounded tile) and the middle is opaque.
        assert_eq!(icon.rgba[3], 0);
        let middle = ((64 * 128 + 8) * 4 + 3) as usize;
        assert_eq!(icon.rgba[middle], 255);
    }
}
