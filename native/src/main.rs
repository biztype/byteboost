#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod bridge;
mod browsers;
mod checksum;
mod extension;
mod grabber;
mod instance;
mod mega;
mod notify;
mod remote;
mod scan;
mod manager;
mod model;
mod torrent;
mod transfer;
mod ui;
mod update;
mod video;
mod wake;
mod ytdlp_setup;

use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Capture {
    file: PathBuf,
    frames: u32,
    outcome: Arc<Mutex<Option<Result<(), String>>>>,
}

struct Parcel {
    desktop: ui::Desktop,
    /// Frames left before a start with --minimized puts the window away.
    minimize_in: Option<u8>,
    /// Started by the browser: drawing on until the window can hide behind the tray icon.
    hide_in: Option<u8>,
    capture: Option<Capture>,
    _capture_storage: Option<tempfile::TempDir>,
}

impl eframe::App for Parcel {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.desktop.draw(context);
        notify::drawn();
        // eframe shows the window after its first frame, so wait for that.
        match self.minimize_in {
            Some(0) => {
                context.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.minimize_in = None;
            }
            Some(frames) => {
                self.minimize_in = Some(frames - 1);
                context.request_repaint();
            }
            None => {}
        }
        if let Some(frames) = self.hide_in {
            // The first frame shows the window (off the screen); the tray icon takes a moment.
            if frames < 100 && (notify::in_tray() || frames == 0) {
                self.desktop.put_away(context);
                self.hide_in = None;
            } else {
                self.hide_in = Some(frames - 1);
                context.request_repaint_after(Duration::from_millis(16));
            }
        }
        if let Some(capture) = &mut self.capture {
            context.request_repaint_after(Duration::from_millis(16));
            capture.frames += 1;
            if capture.frames == 120 {
                context.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::UserData::default(),
                ));
            }
            if let Some(picture) = context.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) {
                let result =
                    save_picture(&capture.file, &picture).map_err(|error| error.to_string());
                *capture.outcome.lock().unwrap() = Some(result);
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if capture.frames == 360 {
                *capture.outcome.lock().unwrap() =
                    Some(Err("The window did not return a screenshot.".into()));
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn save_picture(path: &Path, picture: &egui::ColorImage) -> image::ImageResult<()> {
    let bytes: Vec<u8> = picture
        .pixels
        .iter()
        .flat_map(|color| color.to_srgba_unmultiplied())
        .collect();
    image::save_buffer_with_format(
        path,
        &bytes,
        picture.width() as u32,
        picture.height() as u32,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
}

/// The title-bar and taskbar icon, decoded from the bundled PNG.
pub fn window_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../assets/byteboost-macos.png");
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../assets/byteboost.png");
    let picture = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
    .ok()?
    .into_rgba8();
    Some(egui::IconData {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

fn main() {
    instance::install_crash_reporter();
    if let Err(error) = launch() {
        eprintln!("{error}");
        // Release builds have no console, so show the reason in a message box.
        if cfg!(not(debug_assertions)) {
            instance::show_error(&format!("{} couldn't start.\n\n{error}", model::APP_NAME));
        }
        std::process::exit(1);
    }
}

fn launch() -> Result<(), Box<dyn std::error::Error>> {
    let given: Vec<_> = std::env::args_os().skip(1).collect();
    if wake::from_browser(&given) {
        return Ok(wake::answer()?);
    }
    let mut args = given.into_iter();
    let mut minimized = false;
    let mut hidden = false;
    let capture_file = match args.next() {
        None => None,
        // Used when Windows starts ByteBoost at sign-in: ready for the browser, out of the way.
        Some(flag) if flag == "--minimized" => {
            minimized = true;
            None
        }
        // Used when the browser extension starts ByteBoost: only its download form shows.
        Some(flag) if flag == "--hidden" => {
            hidden = true;
            None
        }
        Some(flag) if flag == "--screenshot" => {
            let path = args
                .next()
                .ok_or("Provide a PNG destination after --screenshot.")?;
            Some(std::path::absolute(path)?)
        }
        Some(_) => return Err("Usage: parcel-downloads [--minimized | --hidden | --screenshot <file.png>]".into()),
    };
    if args.next().is_some() {
        return Err("Usage: parcel-downloads [--minimized | --hidden | --screenshot <file.png>]".into());
    }
    // Only one ByteBoost at a time: a second launch brings the open window forward.
    let _instance = if capture_file.is_none() {
        match instance::claim(hidden) {
            Some(held) => Some(held),
            None => return Ok(()),
        }
    } else {
        None
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(model::APP_NAME)
        .with_inner_size([1030.0, 690.0])
        .with_min_inner_size([775.0, 545.0])
        // Like Motrix: no system title bar; the app draws its own window buttons.
        .with_decorations(false)
        .with_resizable(true);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if hidden {
        viewport = viewport.with_position([-20000.0, -20000.0]).with_active(false);
    }
    let capture_storage = if let Some(path) = &capture_file {
        let parent = path
            .parent()
            .ok_or("Could not determine the PNG directory.")?;
        std::fs::create_dir_all(parent)?;
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        Some(tempfile::tempdir_in(parent)?)
    } else {
        None
    };
    let options = eframe::NativeOptions {
        viewport,
        #[cfg(target_os = "macos")]
        event_loop_builder: capture_file.as_ref().map(|_| {
            Box::new(|builder: &mut winit::event_loop::EventLoopBuilder<_>| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                builder.with_activate_ignoring_other_apps(false);
            }) as eframe::EventLoopBuilderHook
        }),
        ..Default::default()
    };
    let capturing = capture_file.is_some();
    let outcome = Arc::new(Mutex::new(None));
    let app_outcome = outcome.clone();
    eframe::run_native(
        model::APP_NAME,
        options,
        Box::new(move |context| {
            let storage = capture_storage
                .as_ref()
                .map_or_else(model::storage_folder, |temp| temp.path().into());
            let mut desktop = ui::Desktop::new(&context.egui_ctx, Some(storage));
            if capture_file.is_some() && std::env::var_os("PARCEL_DEMO").is_some() {
                desktop.seed_demo();
            }
            if let (Some(_), Ok(page)) = (&capture_file, std::env::var("PARCEL_PAGE")) {
                desktop.set_page(&page);
            }
            if capture_file.is_none() {
                let egui = context.egui_ctx.clone();
                desktop.attach_bridge(bridge::start(move || egui.request_repaint()));
                desktop.attach_notifier(notify::Notifier::start(model::APP_NAME));
                desktop.register_with_browsers();
            }
            let capture = capture_file.map(|file| Capture {
                file,
                frames: 0,
                outcome: app_outcome,
            });
            Ok(Box::new(Parcel {
                desktop,
                minimize_in: minimized.then_some(1),
                hide_in: hidden.then_some(100),
                capture,
                _capture_storage: capture_storage,
            }))
        }),
    )?;
    if capturing {
        outcome
            .lock()
            .unwrap()
            .take()
            .ok_or("The window was closed before saving its picture.")??;
    }
    Ok(())
}
