//keyboards soup supports
//CHECK AFTER EACH BUMP ALERT ALARM ALERT
pub struct AnalogKeyboard {
    pub id: &'static str,
    pub name: &'static str,

    //ᴿ needs razer synapse
    //ᴾ polling only on the official firmware
    //ᶠ custom firmware available
    pub notes: &'static str,
    pub vendor: u16,

    //empty = any productId of the vendorID
    pub products: &'static [u16],
}

const fn keyboard(
    id: &'static str,
    name: &'static str,
    notes: &'static str,
    vendor: u16,
    products: &'static [u16],
) -> AnalogKeyboard {
    AnalogKeyboard {
        id,
        name,
        notes,
        vendor,
        products,
    }
}

pub const ANALOG_KEYBOARDS: &[AnalogKeyboard] = &[
    keyboard("drunkdeer", "DrunkDeer keyboards", "", 0x352D, &[]),
    keyboard("keychron-k2-he", "Keychron K2 HE", "ᴾᶠ", 0x3434, &[0x0E20, 0x0E21, 0x0E22]),
    keyboard("keychron-q1-he", "Keychron Q1 HE", "ᴾᶠ", 0x3434, &[0x0B10, 0x0B11, 0x0B12]),
    keyboard("keychron-q3-he", "Keychron Q3 HE", "ᴾᶠ", 0x3434, &[0x0B30]),
    keyboard("keychron-q5-he", "Keychron Q5 HE", "ᴾᶠ", 0x3434, &[0x0B50]),
    keyboard("lemokey-p1-he-ansi", "Lemokey P1 HE ANSI", "ᴾᶠ", 0x362D, &[0x0610]),
    keyboard("lemokey-p1-he-iso", "Lemokey P1 HE ISO", "ᴾᶠ", 0x362D, &[0x0611]),
    keyboard("madlions-mad60he", "Madlions MAD60HE", "ᴾ", 0x373B, &[0x1053, 0x1054, 0x1055, 0x1056, 0x105D]),
    keyboard("madlions-mad68he", "Madlions MAD68HE", "ᴾ", 0x373B, &[0x1058, 0x1059, 0x105A, 0x105C, 0x1125]),
    keyboard("madlions-mad68r", "Madlions MAD68R", "ᴾ", 0x373B, &[0x10A7]),
    keyboard("nuphy", "NuPhy keyboards", "", 0x19F5, &[]),
    keyboard("razer-huntsman-mini-analog", "Razer Huntsman Mini Analog", "ᴿ", 0x1532, &[0x0282]),
    keyboard("razer-huntsman-v2-analog", "Razer Huntsman V2 Analog", "ᴿ", 0x1532, &[0x0266]),
    keyboard("razer-huntsman-v3-pro", "Razer Huntsman V3 Pro", "ᴿ", 0x1532, &[0x02A6]),
    keyboard("razer-huntsman-v3-pro-mini", "Razer Huntsman V3 Pro Mini", "ᴿ", 0x1532, &[0x02B0]),
    keyboard("razer-huntsman-v3-pro-tenkeyless", "Razer Huntsman V3 Pro Tenkeyless", "ᴿ", 0x1532, &[0x02A7]),
    keyboard("wooting", "Wooting keyboards", "", 0x31E3, &[]),
    keyboard("wooting-one-old-firmware", "Wooting One (Old Firmware)", "", 0x03EB, &[0xFF01]),
    keyboard("wooting-two-old-firmware", "Wooting Two (Old Firmware)", "", 0x03EB, &[0xFF02]),
];

pub const ANALOG_FIRMWARE_URL: &str = "https://analogsense.org/firmware/";

pub struct AnalogChoice {
    pub id: &'static str,
    pub label: String,
}

fn label(keyboard: &AnalogKeyboard) -> String {
    let mut label = keyboard.name.to_string();

    for note in keyboard.notes.chars() {
        label.push(' ');
        label.push(note);
    }

    label
}

pub fn analog_choices() -> Vec<AnalogChoice> {
    ANALOG_KEYBOARDS
        .iter()
        .map(|keyboard| AnalogChoice {
            id: keyboard.id,
            label: label(keyboard),
        })
        .collect()
}

pub(super) fn wanted(filter: &str, vid: u16, pid: u16) -> bool {
    ANALOG_KEYBOARDS.iter().any(|keyboard| {
        keyboard.id == filter
            && keyboard.vendor == vid
            && (keyboard.products.is_empty() || keyboard.products.contains(&pid))
    })
}
