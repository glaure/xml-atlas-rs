//! XML Atlas desktop app.

// A window program on Windows: without this, Windows opens a console beside the window when the
// app is started from the Start menu, Explorer or a file. Log output still goes to stderr when
// it is redirected.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod about;
mod agent;
mod app;
mod attribute_table;
mod bookmarks;
mod cell_pane;
mod close_button;
mod command_line;
mod compare_view;
mod diagram;
mod diagram_svg;
mod disk_watch;
mod engine_words;
mod find_bar;
mod fonts;
mod formatted_view;
mod goto_bar;
mod grid;
mod help;
mod highlight;
mod icons;
mod installer;
mod json_grid;
mod keys;
mod lang;
/// The language files' generator, which the build script runs; here to be tested.
#[cfg(test)]
#[path = "../lang/generate.rs"]
mod lang_generate;
#[cfg(target_os = "macos")]
mod macos_open;
mod menu_keys;
mod menu_model;
mod merge_view;
mod native;
mod native_menu;
mod nav;
mod problems_panel;
mod ref_preview;
mod revision_picker;
mod rules_editor;
mod rules_files;
mod rules_status;
mod scroll;
mod settings;
mod settings_window;
mod sizes;
mod split_view;
mod system_theme;
mod table;
mod tabs;
mod text_view;
mod theme;
mod theme_files;
mod theme_preview;
mod tool_icons;
mod tree;
mod update;
mod validation;
mod xpath_bar;
mod zebra;

/// Set to `wgpu` to draw with wgpu instead of OpenGL (D21). The app sets it itself when
/// OpenGL fails, and starts again.
const RENDERER_VAR: &str = "XML_ATLAS_RENDERER";

/// The application id: the name of the desktop entry and icon the Linux packages install
/// (PKG-33), so that the desktop shows the window with them.
const APP_ID: &str = "io.github.glaure.XmlAtlas";

/// The window's icon, for the taskbar on Windows and X11; drawn like
/// `packaging/linux/io.github.glaure.XmlAtlas.svg`. Wayland takes the desktop entry's.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon-64.png");

fn main() -> eframe::Result {
    env_logger::init();
    let (paths, merge_tool) = match command_line::parse(std::env::args_os().skip(1).collect()) {
        Ok(command_line::Start::Open(paths)) => (paths, None),
        Ok(command_line::Start::Merge(tool)) => (Vec::new(), Some(tool)),
        Err(e) => {
            log::error!("{e}");
            std::process::exit(1);
        }
    };
    // For git's merge tool the exit code says whether the result was saved (DIFF-39).
    let saved = merge_tool.as_ref().map(|tool| tool.saved.clone());
    // Files from Finder, the Dock and `open` (D26); elsewhere they come as arguments.
    #[cfg(target_os = "macos")]
    let opened = Some(macos_open::listen());
    #[cfg(not(target_os = "macos"))]
    let opened = None;
    let wgpu = std::env::var(RENDERER_VAR).is_ok_and(|v| v.eq_ignore_ascii_case("wgpu"));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("XML Atlas")
        .with_app_id(APP_ID);
    match eframe::icon_data::from_png_bytes(ICON_PNG) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => log::warn!("window icon: {e}"),
    }
    // Needed before there is a window, so before the app reads its settings (WIN-3).
    let window = settings::Settings::load().window;
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_inner_size([f32::from(window.width), f32::from(window.height)])
            .with_maximized(window.maximized)
            .with_drag_and_drop(true),
        // OpenGL starts in about half the time and memory of wgpu (D21).
        renderer: if wgpu {
            eframe::Renderer::Wgpu
        } else {
            eframe::Renderer::Glow
        },
        ..Default::default()
    };
    let started = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let app_started = started.clone();
    // The app takes the receiver; when it never starts, the files in it go to the restart.
    let opened = std::sync::Arc::new(std::sync::Mutex::new(opened));
    let app_opened = opened.clone();
    let result = eframe::run_native(
        "XML Atlas",
        options,
        Box::new(move |cc| {
            app_started.store(true, std::sync::atomic::Ordering::Relaxed);
            let opened = app_opened.lock().ok().and_then(|mut o| o.take());
            let mut app = app::App::new(cc, paths, opened);
            if let Some(tool) = merge_tool {
                app.run_merge_tool(&cc.egui_ctx, tool);
            }
            Ok(Box::new(app))
        }),
    );
    // OpenGL failed before there was a window: start again with wgpu. A second event loop is
    // not allowed in one process, hence a new one.
    if let Err(e) = &result
        && !wgpu
        && !started.load(std::sync::atomic::Ordering::Relaxed)
    {
        log::warn!("OpenGL failed ({e}); starting again with wgpu");
        // Files from Finder came as an event to this process: the next one gets them as
        // arguments.
        let from_finder: Vec<std::path::PathBuf> = opened
            .lock()
            .ok()
            .and_then(|mut o| o.take())
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        let status = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(std::env::args_os().skip(1))
                .args(from_finder)
                .env(RENDERER_VAR, "wgpu")
                .status()
        });
        match status {
            Ok(s) => std::process::exit(s.code().unwrap_or(1)),
            Err(e) => log::error!("cannot start again with wgpu: {e}"),
        }
    }
    if result.is_ok() && saved.is_some_and(|saved| !saved.get()) {
        std::process::exit(1);
    }
    result
}

#[cfg(test)]
mod tests {
    /// `unsafe` is allowed only in `macos_open.rs` (`docs/decisions.md`, D26).
    #[test]
    fn unsafe_code_is_allowed_only_for_files_from_finder() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut allowing = Vec::new();
        let mut folders = vec![src];
        let mut files = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap();
            if text.contains(&["allow(", "unsafe_code)"].concat()) {
                allowing.push(path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
        assert_eq!(allowing, ["macos_open.rs"]);
    }
}
