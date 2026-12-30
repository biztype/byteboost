//! The windows. Each shows the page `ui/index.html`, which is part of the program, in the
//! system's own web view (WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS).
//! A closed window is gone completely, so ByteBoost by the clock needs little memory.

use crate::app::{App, Pane};
use crate::model::APP_NAME;
use serde_json::Value;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{ResizeDirection, Window, WindowBuilder, WindowId};
use wry::{WebContext, WebView, WebViewBuilder};

/// What reaches the main loop from elsewhere.
pub enum News {
    Page(Pane, String),
    /// A thread has something ready.
    Wake,
}

struct Open {
    pane: Pane,
    // Before the window: it must go first.
    view: WebView,
    window: Window,
    // One each: WebKit takes our page's address only once per context.
    _context: WebContext,
    /// The page is loaded and can be talked to.
    ready: bool,
    /// The state the page has.
    shown: String,
    /// Said before the page was ready.
    early: Vec<String>,
}

pub struct Windows {
    open: Vec<Open>,
    news: EventLoopProxy<News>,
    /// The next main window starts minimised.
    pub start_small: bool,
}

const SMALL: f64 = 560.0;

impl Windows {
    pub fn new(news: EventLoopProxy<News>) -> Self {
        // Some NVIDIA drivers on Linux show an empty window without this.
        #[cfg(target_os = "linux")]
        if std::path::Path::new("/proc/driver/nvidia/version").exists() && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        Self { open: Vec::new(), news, start_small: false }
    }

    pub fn list(&self) -> Vec<Pane> {
        self.open.iter().map(|open| open.pane).collect()
    }

    pub fn is_open(&self, pane: Pane) -> bool {
        self.open.iter().any(|open| open.pane == pane)
    }

    pub fn which(&self, id: WindowId) -> Option<Pane> {
        self.open.iter().find(|open| open.window.id() == id).map(|open| open.pane)
    }

    fn get(&mut self, pane: Pane) -> Option<&mut Open> {
        self.open.iter_mut().find(|open| open.pane == pane)
    }

    /// Opens a window, or brings it to the front. It shows itself once its page is ready.
    pub fn open(&mut self, pane: Pane, target: &EventLoopWindowTarget<News>, app: &App) -> Result<(), String> {
        if let Some(open) = self.get(pane) {
            open.window.set_minimized(false);
            if open.ready {
                open.window.set_visible(true);
                open.window.set_focus();
            }
            return Ok(());
        }
        let light = app.manager.library.settings.theme == "light";
        let screen = target.primary_monitor().map(|monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()));
        let mut look = WindowBuilder::new().with_decorations(false).with_visible(false);
        look = match pane {
            Pane::Main => {
                // Not larger than a small laptop's screen.
                let (width, height) = screen.map_or((1180.0, 780.0), |screen| (1180f64.min(screen.width - 40.0), 780f64.min(screen.height - 80.0)));
                look.with_title(APP_NAME).with_inner_size(LogicalSize::new(width, height)).with_min_inner_size(LogicalSize::new(780.0, 545.0))
            }
            Pane::Form => look.with_title(format!("New download - {APP_NAME}")).with_inner_size(LogicalSize::new(SMALL, 440.0)).with_resizable(false),
            Pane::Steps => look.with_title(format!("Add to browser - {APP_NAME}")).with_inner_size(LogicalSize::new(SMALL, 560.0)).with_resizable(false).with_always_on_top(true),
        };
        if let Some(screen) = screen {
            let at = |width: f64, height: f64| LogicalPosition::new(((screen.width - width) / 2.0).max(0.0), ((screen.height - height) / 2.0).max(0.0));
            look = look.with_position(match pane {
                Pane::Main => at(1180f64.min(screen.width - 40.0), 780f64.min(screen.height - 80.0)),
                Pane::Form => at(SMALL, 440.0),
                // Bottom right, clear of the taskbar and of the browser page's own buttons at the top.
                Pane::Steps => LogicalPosition::new((screen.width - SMALL - 24.0).max(0.0), (screen.height - 560.0 - 90.0).max(0.0)),
            });
        }
        #[cfg(windows)]
        {
            use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
            let icon = tao::window::Icon::from_resource(1, None).ok();
            // Without its own taskbar icon Windows shows a saved copy, which stays old after an update.
            look = look.with_undecorated_shadow(true).with_window_icon(icon.clone()).with_taskbar_icon(icon);
        }
        #[cfg(target_os = "linux")]
        {
            look = look.with_window_icon(icon());
        }
        let window = look.build(target).map_err(|error| trouble(&error.to_string()))?;
        let mut context = WebContext::new(Some(crate::model::storage_folder().join("window")));
        let view = page(pane, &window, &mut context, self.news.clone(), light).map_err(|error| trouble(&error.to_string()))?;
        self.open.push(Open { pane, view, window, _context: context, ready: false, shown: String::new(), early: Vec::new() });
        Ok(())
    }

    pub fn close(&mut self, pane: Pane) {
        self.open.retain(|open| open.pane != pane);
    }

    /// Calls one of the page's functions.
    pub fn tell(&mut self, pane: Pane, what: &str, value: &Value) {
        let Some(open) = self.get(pane) else { return };
        let call = format!("window.{what}({value})");
        if open.ready {
            let _ = open.view.evaluate_script(&call);
        } else {
            open.early.push(call);
        }
    }

    /// Gives every page the current state, if it changed.
    pub fn show(&mut self, app: &mut App) {
        if !self.open.iter().any(|open| open.ready && !open.window.is_minimized()) {
            return;
        }
        let state = app.state().to_string();
        for open in self.open.iter_mut().filter(|open| open.ready && open.shown != state) {
            let _ = open.view.evaluate_script(&format!("window.state({state})"));
            open.shown.clone_from(&state);
        }
    }

    /// Does what a page asks of its own window. False when the message is for the app (too).
    pub fn obey(&mut self, pane: Pane, m: &Value) -> bool {
        let small = std::mem::take(&mut self.start_small);
        let Some(open) = self.get(pane) else { return true };
        let window = &open.window;
        match m["c"].as_str().unwrap_or_default() {
            "ready" => {
                open.ready = true;
                open.shown.clear();
                return false; // the app answers too
            }
            // The page has drawn its first state: only now is there something to see.
            "drawn" => {
                window.set_visible(true);
                if small {
                    window.set_minimized(true);
                } else if pane != Pane::Steps {
                    window.set_focus();
                }
                for call in std::mem::take(&mut open.early) {
                    let _ = open.view.evaluate_script(&call);
                }
            }
            "height" => {
                let most = window.current_monitor().map_or(900.0, |monitor| monitor.size().to_logical::<f64>(monitor.scale_factor()).height - 60.0);
                window.set_inner_size(LogicalSize::new(SMALL, m["px"].as_f64().unwrap_or(440.0).clamp(160.0, most.max(200.0))));
            }
            "win" => match m["do"].as_str().unwrap_or_default() {
                "min" => window.set_minimized(true),
                "max" if pane == Pane::Main => window.set_maximized(!window.is_maximized()),
                "drag" => _ = window.drag_window(),
                "size" if pane == Pane::Main && !window.is_maximized() => {
                    use ResizeDirection::*;
                    _ = window.drag_resize_window(match m["dir"].as_str().unwrap_or_default() {
                        "n" => North,
                        "s" => South,
                        "w" => West,
                        "e" => East,
                        "nw" => NorthWest,
                        "ne" => NorthEast,
                        "sw" => SouthWest,
                        _ => SouthEast,
                    });
                }
                _ => {}
            },
            _ => {
                self.start_small = small;
                return false;
            }
        }
        true
    }
}

fn trouble(details: &str) -> String {
    let help = if cfg!(windows) {
        "It needs \"Microsoft Edge WebView2 Runtime\", which is free from Microsoft and part of Windows 11."
    } else {
        "It needs WebKitGTK 4.1 (libwebkit2gtk-4.1-0)."
    };
    format!("{APP_NAME} could not open its window. {help}\n\nDetails: {details}")
}

fn page(pane: Pane, window: &Window, context: &mut WebContext, news: EventLoopProxy<News>, light: bool) -> wry::Result<WebView> {
    let address = match pane {
        Pane::Main => "app://localhost/",
        Pane::Form => "app://localhost/?form",
        Pane::Steps => "app://localhost/?steps",
    };
    let build = WebViewBuilder::new_with_web_context(context)
        .with_custom_protocol("app".into(), |_, asked| {
            // icon/pdf: what this computer shows for such files.
            if let Some(ending) = asked.uri().path().strip_prefix("/icon/") {
                let icon = crate::icons::of(ending);
                return wry::http::Response::builder()
                    .status(if icon.is_some() { 200 } else { 204 })
                    .header("Content-Type", "image/png")
                    .body(icon.unwrap_or_default().into())
                    .unwrap();
            }
            // Our own page only, and nothing from the internet inside it.
            let rules = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' app: data:";
            wry::http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Content-Security-Policy", rules)
                .body(include_bytes!("../ui/index.html").as_slice().into())
                .unwrap()
        })
        .with_url(address)
        // These windows only ever show our own page.
        .with_navigation_handler(|to| to.starts_with("app://localhost") || to.starts_with("http://app.localhost"))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_background_color(if light { (237, 241, 248, 255) } else { (9, 11, 17, 255) })
        .with_ipc_handler(move |message| _ = news.send_event(News::Page(pane, message.body().clone())));
    #[cfg(windows)]
    {
        use wry::WebViewBuilderExtWindows;
        // Testing only: lets a script press the buttons in our windows.
        #[cfg(feature = "test-port")]
        let build = build.with_additional_browser_args("--remote-debugging-port=9343 --disable-features=CalculateNativeWinOcclusion");
        build.with_browser_accelerator_keys(false).build(window)
    }
    #[cfg(target_os = "macos")]
    {
        build.build(window)
    }
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        build.build_gtk(window.default_vbox().unwrap())
    }
}

#[cfg(target_os = "linux")]
fn icon() -> Option<tao::window::Icon> {
    let picture = image::load_from_memory_with_format(include_bytes!("../assets/byteboost.png"), image::ImageFormat::Png).ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    tao::window::Icon::from_rgba(picture.into_raw(), width, height).ok()
}
