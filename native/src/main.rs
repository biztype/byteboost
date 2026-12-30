#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod bridge;
mod browsers;
mod checksum;
mod extension;
mod grabber;
mod icons;
mod instance;
mod manager;
mod mega;
mod model;
mod notify;
mod remote;
mod scan;
mod torrent;
mod transfer;
mod update;
mod video;
mod wake;
mod window;
mod ytdlp_setup;

use app::{App, Do, Pane};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use window::{News, Windows};

const USAGE: &str = "Usage: parcel-downloads [--minimized | --hidden]";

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
    // --minimized: Windows starts ByteBoost at sign-in. --hidden: the browser extension or an
    // update starts it. Both keep it out of the way, by the clock.
    let away = match given.as_slice() {
        [] => false,
        [flag] if flag == "--minimized" || flag == "--hidden" => true,
        _ => return Err(USAGE.into()),
    };
    // Only one ByteBoost at a time: a second launch brings the open window forward.
    let Some(only_one) = instance::claim(away) else { return Ok(()) };

    let events = EventLoopBuilder::<News>::with_user_event().build();
    let proxy = events.create_proxy();
    let mut app = App::new(model::storage_folder(), Arc::new(move || _ = proxy.send_event(News::Wake)));
    app.connect();
    let mut windows = Windows::new(events.create_proxy());
    if !away {
        app.todo.push(Do::Open(Pane::Main));
    }
    // Without a tray icon to open the window with, a window put away would be lost.
    let mut check_tray = away.then(|| Instant::now() + Duration::from_secs(10));
    let mut next = Instant::now();
    let mut app = Some(app);
    events.run(move |event, target, flow| {
        let _ = &only_one;
        let Some(running) = app.as_mut() else { return };
        match event {
            Event::UserEvent(News::Page(pane, text)) => {
                let Ok(message) = serde_json::from_str(&text) else { return };
                if !windows.obey(pane, &message) {
                    running.obey(pane, &message);
                    next = Instant::now();
                }
                if message["c"] == "win" && message["do"] == "close" {
                    close(running, pane);
                }
            }
            Event::UserEvent(News::Wake) => next = Instant::now(),
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if let Some(pane) = windows.which(window_id) {
                    close(running, pane);
                }
            }
            // A click on the Mac's Dock.
            Event::Reopen { .. } => running.todo.push(Do::Open(Pane::Main)),
            // Saves the list and takes the tray icon away.
            Event::LoopDestroyed => return app = None,
            _ => {}
        }
        if Instant::now() >= next {
            next = Instant::now() + running.tick();
            windows.show(running);
        }
        if check_tray.is_some_and(|at| Instant::now() > at) {
            check_tray = None;
            if !notify::in_tray() && !windows.is_open(Pane::Main) {
                running.todo.push(Do::Open(Pane::Main));
                windows.start_small = true;
            }
        }
        while !running.todo.is_empty() {
            for task in std::mem::take(&mut running.todo) {
                match task {
                    Do::Open(pane) => {
                        if let Err(error) = windows.open(pane, target, running) {
                            instance::show_error(&error);
                            if pane == Pane::Main && !notify::in_tray() {
                                running.quit();
                            }
                        }
                    }
                    Do::Close(pane) => windows.close(pane),
                    Do::Tell(pane, what, value) => windows.tell(pane, what, &value),
                    Do::Quit => {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                }
                running.open = windows.list();
            }
        }
        *flow = ControlFlow::WaitUntil(next);
    });
}

fn close(app: &mut App, pane: Pane) {
    match pane {
        Pane::Main => app.close_main(),
        _ => app.todo.push(Do::Close(pane)),
    }
}
