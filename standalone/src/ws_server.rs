use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc, watch};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use io_ws_common::input_event::InputEvent;
use io_ws_common::services::config::Config;
use io_ws_common::services::consts::{mouse_button_name, mouse_scroll_name, vk_to_key_name};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ServerStatus {
    pub running: bool,
    pub disabled: bool,
    pub bind_error: Option<String>,
    pub client_count: usize,
    pub clients: Vec<String>,
    pub host: String,
    pub port: u16,
}

pub struct WsState {
    pub rebind_tx: watch::Sender<()>,
    pub input_tx: mpsc::UnboundedSender<InputEvent>,
}

fn is_allowed(event: &InputEvent, cfg: &Config) -> bool {
    match event {
        InputEvent::MouseMove { .. } => cfg.send_mouse_move,
        InputEvent::GamepadButton { .. } | InputEvent::GamepadAxis { .. } => true,
        _ if cfg.key_whitelist.is_empty() => true,

        InputEvent::MouseScroll { rotation, .. } => {
            if cfg.key_whitelist.iter().any(|key| key == "mouse_wheel") {
                return true;
            }

            mouse_scroll_name(*rotation)
                .is_some_and(|name| cfg.key_whitelist.contains(&name.to_string()))
        }

        InputEvent::MouseButton { button, .. } => {
            mouse_button_name(*button)
                .is_some_and(|name| cfg.key_whitelist.contains(&name.to_string()))
        }

        InputEvent::KeyPress { rawcode, .. } | InputEvent::KeyRelease { rawcode, .. } => {
            vk_to_key_name(*rawcode).is_some_and(|name| cfg.key_whitelist.contains(&name.to_string()))
        }

        InputEvent::AnalogDepth { rawcode, .. } => {
            vk_to_key_name(*rawcode).is_some_and(|name| cfg.key_whitelist.contains(&name.to_string()))
        }
    }
}

fn event_to_json(event: &InputEvent) -> Option<String> {
    match event {
        InputEvent::KeyPress { rawcode, timestamp } => Some(format!(
            r#"{{"event_type":"key_pressed","rawcode":{rawcode},"timestamp":{timestamp}}}"#
        )),

        InputEvent::KeyRelease { rawcode, timestamp } => Some(format!(
            r#"{{"event_type":"key_released","rawcode":{rawcode},"timestamp":{timestamp}}}"#
        )),

        InputEvent::MouseButton { button, pressed, timestamp } => {
            let event_type = if *pressed { "mouse_pressed" } else { "mouse_released" };

            Some(format!(
                r#"{{"event_type":"{event_type}","button":{button},"timestamp":{timestamp}}}"#
            ))
        }

        InputEvent::MouseScroll { rotation, timestamp } => Some(format!(
            r#"{{"event_type":"mouse_wheel","rotation":{rotation},"timestamp":{timestamp}}}"#
        )),

        InputEvent::MouseMove { dx, dy, timestamp } => Some(format!(
            r#"{{"event_type":"mouse_moved","dx":{dx},"dy":{dy},"timestamp":{timestamp}}}"#
        )),

        InputEvent::AnalogDepth { rawcode, depth, timestamp } => Some(format!(
            r#"{{"event_type":"analog_depth","rawcode":{rawcode},"depth":{depth:.4},"timestamp":{timestamp}}}"#
        )),

        InputEvent::GamepadButton { pad, button, pressed, value, timestamp } => Some(format!(
            r#"{{"event_type":"gamepad_button","pad":{pad},"button":{button},"pressed":{pressed},"value":{value:.4},"timestamp":{timestamp}}}"#
        )),

        InputEvent::GamepadAxis { pad, axis, value, timestamp } => Some(format!(
            r#"{{"event_type":"gamepad_axis","pad":{pad},"axis":{axis},"value":{value:.4},"timestamp":{timestamp}}}"#
        )),
    }
}

async fn distributor(
    mut input_rx: mpsc::UnboundedReceiver<InputEvent>,
    bcast_tx: Arc<broadcast::Sender<Arc<str>>>,
    local_tx: broadcast::Sender<InputEvent>,
    config: Arc<Mutex<Config>>,
) {
    while let Some(event) = input_rx.recv().await {
        if local_tx.receiver_count() > 0 {
            let _ = local_tx.send(event.clone());
        }

        let allowed = {
            let cfg = config.lock().unwrap();

            is_allowed(&event, &cfg)
        };

        if !allowed {
            continue;
        }

        if let Some(json) = event_to_json(&event) {
            let _ = bcast_tx.send(Arc::from(json.as_str()));
        }
    }
}

async fn handle_connection(
    mut rebind_rx: watch::Receiver<()>,
    stream: tokio::net::TcpStream,
    addr: SocketAddr,
    config: Arc<Mutex<Config>>,
    bcast_tx: Arc<broadcast::Sender<Arc<str>>>,
    status: Arc<Mutex<ServerStatus>>,
    notify: Arc<dyn Fn(&ServerStatus) + Send + Sync>,
) {
    let ws = match accept_async(stream).await {
        Ok(w) => w,

        Err(e) => {
            tracing::warn!("ws handshake failed from {addr}: {e}");
            return;
        }
    };

    let (mut write, mut read) = ws.split();

    let auth_token = config.lock().unwrap().auth_token.clone();

    let authed = loop {
        match read.next().await {
            Some(Ok(Message::Text(msg))) => {
                #[derive(Deserialize)]
                struct AuthMsg {
                    #[serde(rename = "type")]
                    msg_type: String,
                    token: Option<String>,
                }

                match serde_json::from_str::<AuthMsg>(&msg) {
                    Ok(m) if m.msg_type == "auth" => {
                        let token = m.token.unwrap_or_default();

                        if token.is_empty() {
                            let _ = write
                                .send(Message::Text(
                                    r#"{"type":"auth_response","status":"failed"}"#.into(),
                                ))
                                .await;

                            tracing::warn!("auth rejected from {addr}: no token");
                            break false;
                        } else if auth_token.is_empty() || token == auth_token {
                            let _ = write
                                .send(Message::Text(
                                    r#"{"type":"auth_response","status":"success"}"#.into(),
                                ))
                                .await;

                            tracing::info!("client authenticated from {addr}");
                            break true;
                        } else {
                            let _ = write
                                .send(Message::Text(
                                    r#"{"type":"auth_response","status":"failed"}"#.into(),
                                ))
                                .await;

                            tracing::warn!("auth rejected from {addr}: bad token");
                            break false;
                        }
                    }

                    _ => tracing::debug!("unexpected message from {addr}, ignoring"),
                }
            }

            Some(Ok(Message::Close(_))) | None => break false,

            Some(Err(e)) => {
                tracing::warn!("ws error from {addr}: {e}");
                break false;
            }

            _ => {}
        }
    };

    if !authed {
        return;
    }

    {
        let mut state = status.lock().unwrap();

        state.clients.push(addr.to_string());
        state.client_count = state.clients.len();
        tracing::info!("client connected: {addr} (total: {})", state.client_count);
        notify(&state);
    }

    let mut rx = bcast_tx.subscribe();

    loop {
        tokio::select! {
            msg = rx.recv() => {
                match msg {
                    Ok(json) => {
                        if write.send(Message::Text(json.to_string())).await.is_err() {
                            break;
                        }
                    }

                    Err(broadcast::error::RecvError::Closed) => break,

                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!("client {addr} lagged by {n} messages");
                    }
                }
            }

            msg = read.next() => {
                match msg {
                    None | Some(Ok(Message::Close(_))) => break,
                    Some(Err(_)) => break,
                    _ => {}
                }
            }

            changed = rebind_rx.changed() => {
                if changed.is_err() || !config.lock().unwrap().ws_enabled {
                    let _ = write.send(Message::Close(None)).await;

                    break;
                }
            }
        }
    }

    {
        let mut state = status.lock().unwrap();

        state.clients.retain(|connected| connected != &addr.to_string());
        state.client_count = state.clients.len();
        tracing::info!("client disconnected: {addr} (remaining: {})", state.client_count);
        notify(&state);
    }
}

pub async fn run(
    config: Arc<Mutex<Config>>,
    input_rx: mpsc::UnboundedReceiver<InputEvent>,
    local_tx: broadcast::Sender<InputEvent>,
    status: Arc<Mutex<ServerStatus>>,
    mut rebind_rx: watch::Receiver<()>,
    on_status_change: impl Fn(&ServerStatus) + Send + Sync + 'static,
) {
    let notify: Arc<dyn Fn(&ServerStatus) + Send + Sync> = Arc::new(on_status_change);
    let (bcast_tx, _) = broadcast::channel::<Arc<str>>(1024);
    let bcast_tx = Arc::new(bcast_tx);

    {
        let cfg = Arc::clone(&config);
        let btx = Arc::clone(&bcast_tx);

        tokio::spawn(async move { distributor(input_rx, btx, local_tx, cfg).await });
    }

    loop {
        let (host, port, enabled) = {
            let cfg = config.lock().unwrap();

            (cfg.host.clone(), cfg.port, cfg.ws_enabled)
        };

        if !enabled {
            {
                let mut state = status.lock().unwrap();

                state.running = false;
                state.disabled = true;
                state.bind_error = None;
                state.host = host;
                state.port = port;
                notify(&state);
            }

            tracing::info!("ws server is turned off");

            if rebind_rx.changed().await.is_err() {
                return;
            }

            continue;
        }

        let bind_addr = format!("{host}:{port}");

        match TcpListener::bind(&bind_addr).await {
            Ok(listener) => {
                {
                    let mut state = status.lock().unwrap();

                    state.running = true;
                    state.disabled = false;
                    state.bind_error = None;
                    state.host = host.clone();
                    state.port = port;
                    notify(&state);
                }

                tracing::info!("ws server listening on ws://{bind_addr}");

                loop {
                    tokio::select! {
                        conn = listener.accept() => {
                            match conn {
                                Ok((stream, addr)) => {
                                    let cfg = Arc::clone(&config);
                                    let broadcast = Arc::clone(&bcast_tx);
                                    let status = Arc::clone(&status);
                                    let notify = Arc::clone(&notify);
                                    let rebind = rebind_rx.clone();

                                    tokio::spawn(async move {
                                        handle_connection(rebind, stream, addr, cfg, broadcast, status, notify).await;
                                    });
                                }

                                Err(e) => tracing::warn!("accept error: {e}"),
                            }
                        }

                        //errs once the app drops the sender on shutdown
                        changed = rebind_rx.changed() => {
                            if changed.is_err() {
                                return;
                            }

                            break;
                        }
                    }
                }
            }

            Err(e) => {
                let kind = bind_error_kind(&e);

                tracing::error!("failed to bind {bind_addr}: {e} ({kind})");

                {
                    let mut state = status.lock().unwrap();

                    state.running = false;
                    state.disabled = false;
                    state.bind_error = Some(kind.to_string());
                    state.host = host;
                    state.port = port;
                    notify(&state);
                }

                if rebind_rx.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

fn bind_error_kind(e: &std::io::Error) -> &'static str {
    match e.kind() {
        std::io::ErrorKind::AddrInUse => "inuse",
        std::io::ErrorKind::PermissionDenied => "denied",
        _ => "oserror",
    }
}
