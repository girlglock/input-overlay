use tokio::sync::mpsc::UnboundedSender;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app::AppMsg;
use crate::ui;

//tray checkboxes
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TrayState {
    pub ws_enabled: bool,
    pub overlay_enabled: bool,
    pub overlay_unlocked: bool,
    pub overlay_lockable: bool,
}

pub struct Tray {
    state: TrayState,

    #[cfg(windows)]
    thread_id: u32,

    #[cfg(windows)]
    state_tx: std::sync::mpsc::Sender<TrayState>,

    #[cfg(windows)]
    thread: Option<std::thread::JoinHandle<()>>,

    #[cfg(target_os = "linux")]
    built: Option<BuiltTray>,
}

struct BuiltTray {
    _tray: TrayIcon,
    ws_item: CheckMenuItem,
    overlay_item: CheckMenuItem,
    unlock_item: CheckMenuItem,
}

impl BuiltTray {
    fn apply(&self, state: TrayState) {
        self.ws_item.set_checked(state.ws_enabled);
        self.overlay_item.set_checked(state.overlay_enabled);
        self.unlock_item.set_checked(state.overlay_unlocked);
        self.unlock_item.set_enabled(state.overlay_lockable);
    }
}

fn build_tray(tx: UnboundedSender<AppMsg>, state: TrayState) -> Option<BuiltTray> {
    let configurator_item = MenuItem::with_id("configurator", "Open Configurator", true, None);
    let settings_item = MenuItem::with_id("settings", "Settings", true, None);
    let ws_item = CheckMenuItem::with_id("ws", "WS Server", true, state.ws_enabled, None);
    let overlay_item = CheckMenuItem::with_id("overlay", "On-Screen Overlay", true, state.overlay_enabled, None);

    let unlock_item = CheckMenuItem::with_id(
        "overlay-unlock",
        "Unlock On-Screen Overlay",
        state.overlay_lockable,
        state.overlay_unlocked,
        None,
    );

    let quit_item = MenuItem::with_id("quit", "Exit", true, None);
    let separator = PredefinedMenuItem::separator();
    let separator_2 = PredefinedMenuItem::separator();

    let menu = Menu::with_items(&[
        &configurator_item,
        &settings_item,
        &separator,
        &ws_item,
        &overlay_item,
        &unlock_item,
        &separator_2,
        &quit_item,
    ])
    .ok()?;

    let Some((rgba, width, height)) = ui::app_icon() else {
        tracing::warn!("no window icon available for tray");
        return None;
    };

    let icon = Icon::from_rgba(rgba, width, height).ok()?;

    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("Input Overlay")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()?;

    let menu_tx = tx.clone();

    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let msg = match event.id.as_ref() {
            "configurator" => {
                crate::system::open_url(crate::system::CONFIGURATOR_URL);
                return;
            }

            "settings" => AppMsg::ToggleSettings,
            "ws" => AppMsg::ToggleWs,
            "overlay" => AppMsg::ToggleOverlay,
            "overlay-unlock" => AppMsg::ToggleOverlayLock,
            "quit" => AppMsg::Quit,
            _ => return,
        };

        let _ = menu_tx.send(msg);
    }));

    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let _ = tx.send(AppMsg::ToggleSettings);
        }
    }));

    Some(BuiltTray { _tray: tray, ws_item, overlay_item, unlock_item })
}

#[cfg(windows)]
const WM_APP_TRAY_STATE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;

impl Tray {
    #[cfg(windows)]
    pub fn spawn(tx: UnboundedSender<AppMsg>, state: TrayState) -> Tray {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, TranslateMessage, MSG};

        let (id_tx, id_rx) = std::sync::mpsc::channel();
        let (state_tx, state_rx) = std::sync::mpsc::channel::<TrayState>();

        let thread = std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                let built = build_tray(tx, state);
                let _ = id_tx.send(unsafe { GetCurrentThreadId() });

                unsafe {
                    let mut msg: MSG = std::mem::zeroed();

                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_APP_TRAY_STATE {
                            if let (Some(built), Some(state)) = (&built, state_rx.try_iter().last()) {
                                built.apply(state);
                            }

                            continue;
                        }

                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .ok();

        let thread_id = id_rx.recv().unwrap_or(0);

        Tray { state, thread_id, state_tx, thread }
    }

    #[cfg(target_os = "linux")]
    pub fn spawn(tx: UnboundedSender<AppMsg>, state: TrayState) -> Tray {
        Tray { state, built: build_tray(tx, state) }
    }

    pub fn sync(&mut self, state: TrayState) {
        if self.state == state {
            return;
        }

        self.state = state;

        #[cfg(target_os = "linux")]
        if let Some(built) = &self.built {
            built.apply(state);
        }

        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;

            let _ = self.state_tx.send(state);

            unsafe { PostThreadMessageW(self.thread_id, WM_APP_TRAY_STATE, 0, 0) };
        }
    }
}

#[cfg(windows)]
impl Drop for Tray {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};

        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
