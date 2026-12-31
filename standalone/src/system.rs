pub const CONFIGURATOR_URL: &str = "https://overlay.girlglock.com";

pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", url])
            .creation_flags(0x08000000)
            .spawn();
    }

    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

//mfw im trying to guess the local ip and sort vpns out
pub fn local_ipv4() -> Option<std::net::Ipv4Addr> {
    const VIRTUAL: [&str; 9] = ["warp", "tailscale", "zerotier", "vethernet", "wsl", "docker", "virtualbox", "vmware", "vpn"];
    
    let rank = |name: &str, ip: std::net::Ipv4Addr| {
        let [first, second, ..] = ip.octets();
        
        let range = match (first, second) {
            (192, 168) => 0,
            (10, _) => 1,
            (172, 16..=31) => 2,
            _ => 3,
        };
        
        let name = name.to_ascii_lowercase();
        let virtual_penalty = if VIRTUAL.iter().any(|marker| name.contains(marker)) { 10 } else { 0 };
        
        range + virtual_penalty
    };
    
    if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .filter_map(|iface| match iface.ip() {
            std::net::IpAddr::V4(ip) => Some((iface.name, ip)),
            std::net::IpAddr::V6(_) => None,
        })
        .filter(|(_, ip)| {
            let [first, second, ..] = ip.octets();

            !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() && !(first == 100 && (64..128).contains(&second))
        })
        .min_by_key(|(name, ip)| rank(name, *ip))
        .map(|(_, ip)| ip)
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();

        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }

        let mut elev = TOKEN_ELEVATION::default();
        let mut size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut elev as *mut _ as *mut _), size, &mut size).is_ok();
        let _ = CloseHandle(token);

        ok && elev.TokenIsElevated != 0
    }

    #[cfg(target_os = "linux")]
    {
        true
    }
}

//for whitelist
pub fn key_name(code: iced::keyboard::key::Code) -> Option<&'static str> {
    use iced::keyboard::key::Code;

    Some(match code {
        Code::Escape => "key_escape",
        Code::Digit1 => "key_1",
        Code::Digit2 => "key_2",
        Code::Digit3 => "key_3",
        Code::Digit4 => "key_4",
        Code::Digit5 => "key_5",
        Code::Digit6 => "key_6",
        Code::Digit7 => "key_7",
        Code::Digit8 => "key_8",
        Code::Digit9 => "key_9",
        Code::Digit0 => "key_0",
        Code::Minus => "key_minus",
        Code::Equal => "key_equals",
        Code::Backspace => "key_backspace",
        Code::Tab => "key_tab",
        Code::KeyQ => "key_q",
        Code::KeyW => "key_w",
        Code::KeyE => "key_e",
        Code::KeyR => "key_r",
        Code::KeyT => "key_t",
        Code::KeyY => "key_y",
        Code::KeyU => "key_u",
        Code::KeyI => "key_i",
        Code::KeyO => "key_o",
        Code::KeyP => "key_p",
        Code::BracketLeft => "key_openbracket",
        Code::BracketRight => "key_closebracket",
        Code::Backslash => "key_backslash",
        Code::CapsLock => "key_capslock",
        Code::KeyA => "key_a",
        Code::KeyS => "key_s",
        Code::KeyD => "key_d",
        Code::KeyF => "key_f",
        Code::KeyG => "key_g",
        Code::KeyH => "key_h",
        Code::KeyJ => "key_j",
        Code::KeyK => "key_k",
        Code::KeyL => "key_l",
        Code::Semicolon => "key_semicolon",
        Code::Quote => "key_apostrophe",
        Code::Enter => "key_enter",
        Code::ShiftLeft => "key_leftshift",
        Code::KeyZ => "key_z",
        Code::KeyX => "key_x",
        Code::KeyC => "key_c",
        Code::KeyV => "key_v",
        Code::KeyB => "key_b",
        Code::KeyN => "key_n",
        Code::KeyM => "key_m",
        Code::Comma => "key_comma",
        Code::Period => "key_period",
        Code::Slash => "key_slash",
        Code::ShiftRight => "key_rightshift",
        Code::ControlLeft => "key_leftctrl",
        Code::SuperLeft => "key_leftwin",
        Code::AltLeft => "key_leftalt",
        Code::Space => "key_space",
        Code::AltRight => "key_rightalt",
        Code::SuperRight => "key_rightwin",
        Code::ContextMenu => "key_menu",
        Code::ControlRight => "key_rightctrl",
        Code::ArrowLeft => "key_leftarrow",
        Code::ArrowUp => "key_uparrow",
        Code::ArrowRight => "key_rightarrow",
        Code::ArrowDown => "key_downarrow",
        Code::Insert => "key_insert",
        Code::Delete => "key_delete",
        Code::Home => "key_home",
        Code::End => "key_end",
        Code::PageUp => "key_pageup",
        Code::PageDown => "key_pagedown",
        Code::PrintScreen => "key_printscreen",
        Code::ScrollLock => "key_scrolllock",
        Code::Pause => "key_pause",
        Code::NumLock => "key_numlock",
        Code::NumpadDivide => "key_numpad_divide",
        Code::NumpadMultiply => "key_numpad_multiply",
        Code::NumpadSubtract => "key_numpad_subtract",
        Code::NumpadAdd => "key_numpad_add",
        Code::NumpadEnter => "key_numpad_enter",
        Code::NumpadDecimal => "key_numpad_decimal",
        Code::Numpad0 => "key_numpad_0",
        Code::Numpad1 => "key_numpad_1",
        Code::Numpad2 => "key_numpad_2",
        Code::Numpad3 => "key_numpad_3",
        Code::Numpad4 => "key_numpad_4",
        Code::Numpad5 => "key_numpad_5",
        Code::Numpad6 => "key_numpad_6",
        Code::Numpad7 => "key_numpad_7",
        Code::Numpad8 => "key_numpad_8",
        Code::Numpad9 => "key_numpad_9",
        Code::Backquote => "key_grave",
        Code::IntlBackslash => "key_iso_backslash",
        Code::Fn => "key_fn",
        Code::F1 => "key_f1",
        Code::F2 => "key_f2",
        Code::F3 => "key_f3",
        Code::F4 => "key_f4",
        Code::F5 => "key_f5",
        Code::F6 => "key_f6",
        Code::F7 => "key_f7",
        Code::F8 => "key_f8",
        Code::F9 => "key_f9",
        Code::F10 => "key_f10",
        Code::F11 => "key_f11",
        Code::F12 => "key_f12",
        Code::F13 => "key_f13",
        Code::F14 => "key_f14",
        Code::F15 => "key_f15",
        Code::F16 => "key_f16",
        Code::F17 => "key_f17",
        Code::F18 => "key_f18",
        Code::F19 => "key_f19",
        Code::F20 => "key_f20",
        Code::F21 => "key_f21",
        Code::F22 => "key_f22",
        Code::F23 => "key_f23",
        Code::F24 => "key_f24",
        _ => return None,
    })
}

pub fn mouse_button_name(button: iced::mouse::Button) -> Option<&'static str> {
    use iced::mouse::Button;

    Some(match button {
        Button::Left => "mouse_left",
        Button::Right => "mouse_right",
        Button::Middle => "mouse_middle",
        Button::Back => "mouse_4",
        Button::Forward => "mouse_5",
        Button::Other(_) => return None,
    })
}
