//guh
import { KEY_CODES, MOUSE_CODES, COLOR_PICKERS, LOCAL_INSTANCE, StylePresets, LayoutPresets } from "../consts.js";
import { STYLE_OVERRIDE_KEYS, SCROLL_TYPES, JOYSTICK_TYPES, normalizePipeType } from "./keyLayoutParser.js";
import { LEGACY_TO_CURRENT } from "./settingsFieldMap.js";
import { GamepadManager } from "./gamepadManager.js";

const LAYOUT_ORIGIN = { x: 0, y: 0 };
const SAVED_STYLES_KEY = "overlay_saved_styles";
const SAVED_LAYOUTS_KEY = "overlay_saved_layouts";

const ELEMENT_CATALOG = [
    {
        id: "keyboard", label: "keyboard", groups: [
            { label: "letters", tiles: [..."abcdefghijklmnopqrstuvwxyz"].map(l => [`key_${l}`, l.toUpperCase()]) },
            { label: "numbers", tiles: [..."1234567890"].map(n => [`key_${n}`, n]) },
            {
                label: "modifiers", tiles: [
                    ["key_leftshift", "L SHIFT"], ["key_rightshift", "R SHIFT"],
                    ["key_leftctrl", "L CTRL"], ["key_rightctrl", "R CTRL"],
                    ["key_leftalt", "L Alt"], ["key_rightalt", "R Alt"],
                    ["key_leftwin", "Win"], ["key_menu", "Menu"],
                    ["key_capslock", "Caps"], ["key_tab", "Tab"], ["key_escape", "Esc"],
                ]
            },
            {
                label: "editing", tiles: [
                    ["key_space", "Space", 3], ["key_enter", "Enter", 2], ["key_backspace", "BS", 2],
                    ["key_delete", "Del"], ["key_insert", "Ins"],
                    ["key_home", "Home"], ["key_end", "End"],
                    ["key_pageup", "PgUp"], ["key_pagedown", "PgDn"],
                ]
            },
            {
                label: "arrows", tiles: [
                    ["key_leftarrow", "←"], ["key_uparrow", "↑"], ["key_downarrow", "↓"], ["key_rightarrow", "→"],
                ]
            },
            { label: "function", tiles: Array.from({ length: 24 }, (_, i) => [`key_f${i + 1}`, `F${i + 1}`]) },
            {
                label: "symbols", tiles: [
                    ["key_minus", "-"], ["key_equals", "="], ["key_openbracket", "["], ["key_closebracket", "]"],
                    ["key_backslash", "\\"], ["key_semicolon", ";"], ["key_apostrophe", "'"],
                    ["key_comma", ","], ["key_period", "."], ["key_slash", "/"],
                    ["key_iso_backslash", "ISO\\"],
                ]
            },
            {
                label: "numpad", tiles: [
                    ["key_numpad_7", "7"], ["key_numpad_8", "8"], ["key_numpad_9", "9"], ["key_numpad_divide", "÷"],
                    ["key_numpad_4", "4"], ["key_numpad_5", "5"], ["key_numpad_6", "6"], ["key_numpad_multiply", "×"],
                    ["key_numpad_1", "1"], ["key_numpad_2", "2"], ["key_numpad_3", "3"], ["key_numpad_subtract", "−"],
                    ["key_numpad_0", "0", 2], ["key_numpad_decimal", "."], ["key_numpad_add", "+"],
                    ["key_numpad_enter", "Ent"], ["key_numlock", "NL"],
                ]
            },
            {
                label: "misc", tiles: [
                    ["input_history", "history", 3]
                ]
            },
        ]
    },
    {
        id: "mouse", label: "mouse", groups: [
            {
                label: "buttons", tiles: [
                    ["mouse_left", "M1"], ["mouse_right", "M2"], ["mouse_middle", "M3"],
                    ["mouse_4", "M4"], ["mouse_5", "M5"],
                ]
            },
            {
                label: "scroll", tiles: [
                    ["scroller", "wheel"], ["scroll_updown", "↑↓"], ["scroll_up", "↑"], ["scroll_down", "↓"],
                ]
            },
            {
                label: "pad", tiles: [
                    ["mouse_pad", "mouse pad", 3]
                ]
            },
        ]
    },
    {
        id: "gamepad", label: "gamepad", groups: [
            { label: "face", tiles: [["gp_a", "A"], ["gp_b", "B"], ["gp_x", "X"], ["gp_y", "Y"]] },
            { label: "shoulders", tiles: [["gp_lb", "LB"], ["gp_rb", "RB"], ["gp_lt", "LT"], ["gp_rt", "RT"]] },
            { label: "d-pad", tiles: [["gp_up", "↑"], ["gp_down", "↓"], ["gp_left", "←"], ["gp_right", "→"]] },
            {
                label: "system", tiles: [
                    ["gp_select", "Back"], ["gp_start", "Menu"], ["gp_guide", "Home"], ["gp_ls", "LS"], ["gp_rs", "RS"],
                ]
            },
            {
                label: "sticks", tiles: [
                    ["gp_joystick_ls", "L stick", 2], ["gp_joystick_rs", "R stick", 2],
                ]
            },
        ]
    },
];

const MOUSE_BUTTON_TYPES = new Set(["mouse_left", "mouse_right", "mouse_middle", "mouse_4", "mouse_5"]);
const isGamepadButton = (type) => type.startsWith("gp_") && !type.startsWith("gp_joystick");

//which inputs each kind of key field can actually use
const KEY_PICKER_SCOPES = {
    //input history logs anything with a press, scroll ticks become short presses
    history: (t) => t.startsWith("key_") || MOUSE_BUTTON_TYPES.has(t) || t === "scroll_up" || t === "scroll_down" || isGamepadButton(t),
    //regular elements bind keys, mouse buttons and gamepad buttons
    binding: (t) => t.startsWith("key_") || MOUSE_BUTTON_TYPES.has(t) || isGamepadButton(t),
    //scroller aliases are only registered for keys and mouse buttons
    alias: (t) => t.startsWith("key_") || MOUSE_BUTTON_TYPES.has(t),
};

const parseKeyList = (str) => String(str ?? "").trim().split(/[|,\s]+/).filter(Boolean);

function flashBtn(btn, label, original, ms = 2000) {
    btn.textContent = label;
    btn.classList.add("copied");
    setTimeout(() => { btn.textContent = original; btn.classList.remove("copied"); }, ms);
}

export function convertLegacyRows(settings, layoutParser) {
    const U = 50, GAP = 8 * (parseFloat(settings.key_gap_scale) / 100 || 1);
    const defs = [];

    const parseUStr = (uStr) => {
        if (!uStr) return 1;
        const m = uStr.match(/^u(\d+)(?:-(\d+))?$/);
        if (!m) return 1;
        const dec = m[2] ? (m[2].length === 1 ? parseInt(m[2]) * 10 : parseInt(m[2])) : 0;
        return parseInt(m[1]) + dec / 100;
    };

    const LEGACY_WIDTH_U = { "wide": 1.5, "extra-wide": 2, "super-wide": 3.4 };
    const parseWFromClass = (cls) => {
        if (!cls) return 1;
        for (const t of cls.split(/\s+/)) {
            if (LEGACY_WIDTH_U[t] !== undefined) return LEGACY_WIDTH_U[t];
            if (/^u\d/.test(t)) return parseUStr(t);
            const wm = t.match(/^w-(\d+)(?:-(\d+))?u$/);
            if (wm) {
                const dec = wm[2] ? (wm[2].length === 1 ? parseInt(wm[2]) * 10 : parseInt(wm[2])) : 0;
                return parseInt(wm[1]) + dec / 100;
            }
        }
        return 1;
    };

    const convertRow = (items, yOffset) => {
        let xOffset = 0;
        for (const item of items) {
            if (item.type === "dummy" || item.type === "br") continue;

            if (item.type === "mouse_pad") {
                const wU = parseUStr(item.widthClass);
                const hU = parseUStr(item.heightClass);
                const anchor = item.anchor || "a-tl";
                const anchorH = anchor[3], anchorV = anchor[2];
                //ICIF:
                //legacy row system used marginLeft:-GAP (right) and marginLeft:-GAP/2 (center) to pull
                //the no width container back relative to its pos
                const gapShift = anchorH === "r" ? GAP : anchorH === "c" ? GAP / 2 : 0;
                const padX = anchorH === "r" ? xOffset - gapShift - wU * U : anchorH === "c" ? xOffset - gapShift - (wU * U) / 2 : xOffset;
                const padY = anchorV === "b" ? yOffset + U - hU * U : anchorV === "c" ? yOffset + (U - hU * U) / 2 : yOffset;
                defs.push({ type: "mouse_pad", w: wU, h: hU, x: padX, y: padY });
                continue;
            }

            if (item.type === "gp_joystick") {
                const wU = parseUStr(item.widthClass);
                const hU = parseUStr(item.heightClass || item.widthClass);
                const type = item.stickId === "gp_ls" ? "gp_joystick_ls" : "gp_joystick_rs";
                const anchor = item.anchor || "a-tl";
                const anchorH = anchor[3], anchorV = anchor[2];
                const joyX = anchorH === "r" ? xOffset - wU * U : anchorH === "c" ? xOffset - (wU * U) / 2 : xOffset;
                const joyY = anchorV === "b" ? yOffset + U - hU * U : anchorV === "c" ? yOffset + (U - hU * U) / 2 : yOffset;
                defs.push({ type, w: wU, h: hU, x: joyX, y: joyY });
                continue;
            }

            const isInvis = item.class?.includes("invisible") || item.label === "invis";
            if (isInvis) {
                const wU = parseWFromClass(item.class?.replace("invisible", "").trim()) || 1;
                xOffset += wU * U + GAP;
                continue;
            }

            const w = parseWFromClass(item.class);
            //legacy used { width: 70px } on the scroller
            //u1 gives 50px; u1-0/u1-00 dont have any width syntax so fall back to 70px
            const scrollW = (() => {
                const token = item.class?.split(/\s+/).find(t => /^u\d/.test(t));
                if (!token) return 70 / U;
                const m = token.match(/^u(\d+)(?:-(\d+))?$/);
                if (!m || (m[2] && parseInt(m[2]) === 0)) return 70 / U;
                return w;
            })();
            let def;

            if (item.type === "scroller") {
                def = { type: "scroller", labels: [...(item.labels || [])], w: scrollW, h: 1, x: xOffset, y: yOffset };
            } else if (item.type === "scroll_updown") {
                def = { type: "scroll_updown", labels: [...(item.labels || [])], w: scrollW, h: 1, x: xOffset, y: yOffset };
            } else if (item.type === "scroll_up") {
                def = { type: "scroll_up", label: item.label ?? "", w: scrollW, h: 1, x: xOffset, y: yOffset };
            } else if (item.type === "scroll_down") {
                def = { type: "scroll_down", label: item.label ?? "", w: scrollW, h: 1, x: xOffset, y: yOffset };
            } else if (item.type === "mouse_side") {
                def = { type: "mouse_side", labels: [...(item.labels || [])], w, h: 1, x: xOffset, y: yOffset };
            } else {
                const keyType = item.keys?.length > 1 ? item.keys.join("|") : (item.key ?? item.type);
                def = { type: keyType, label: item.label ?? "", w, h: 1, x: xOffset, y: yOffset };
            }

            defs.push(def);
            xOffset += def.w * U + GAP;
        }
    };

    const rowKeys = ["customLayoutRow1", "customLayoutRow2", "customLayoutRow3", "customLayoutRow4", "customLayoutRow5"];
    let yOffset = 0;

    for (const key of rowKeys) {
        if (!settings[key]) continue;
        const rows = layoutParser.splitByBr(layoutParser.parseCustomLayoutInput(settings[key]));
        for (const row of rows) {
            if (!row.length) continue;
            convertRow(row, yOffset);
            yOffset += U + GAP;
        }
    }

    if (settings.customLayoutMouse) {
        const rows = layoutParser.splitByBr(layoutParser.parseCustomLayoutInput(settings.customLayoutMouse));
        for (const row of rows) {
            if (!row.length) continue;
            convertRow(row, yOffset);
            yOffset += U + GAP;
        }
    }

    if (defs.length) {
        const minX = Math.min(...defs.map(d => d.x));
        const minY = Math.min(...defs.map(d => d.y));
        if (minX !== 0 || minY !== 0) defs.forEach(d => { d.x -= minX; d.y -= minY; });
    }

    return defs;
}

export class ConfiguratorMode {
    constructor(utils, urlManager, layoutParser, visualizer, keyLayoutParser = null) {
        this.utils = utils;
        this.urlManager = urlManager;
        this.layoutParser = layoutParser;
        this.visualizer = visualizer;
        this.keyLayoutParser = keyLayoutParser;
        this.pickrInstances = {};
        this.urlDebounceTimer = null;
        this.rebuildThrottleTimer = null;
        this.rebuildLastFired = 0;
        this.rebuildPending = null;
        this.keyLayoutMode = false;
        this.keyLayoutDefs = [];
        this._klDragState = null;
        this._klGridPx = 6.25;
        this.selectedIndices = new Set();
        this._klUndoStack = [];
        this._klRedoStack = [];
        this._klLastSnapshot = [];

        document.getElementById("configurator").style.display = "flex";
        document.getElementById("overlay").classList.remove("show");

        this.setupBackgroundVideo();
        this.setupCheatSheetToggle();

        setTimeout(() => COLOR_PICKERS.forEach(cp => this.initPickrColorInput(cp.id, cp.defaultColor)), 25);

        const urlParams = new URLSearchParams(window.location.search);
        const DEV_PARAMS = /^(vscode-|_ijt$)/; //for when im too lazy to disable the arg on a fresh install
        const hasParams = urlParams.has("cfg") || Array.from(urlParams.keys()).some(k => k !== "ws" && !DEV_PARAMS.test(k));

        if (hasParams) this.loadSettingsFromLink(true);
        else this.applyDefaultSettings();
        
        if (LOCAL_INSTANCE && !urlParams.has("ws")) this._prefillHostedWsAddress();

        this.setupConfigInputs();
        this.setupPreviewInputListeners();
        this.gamepadManager = new GamepadManager(this.visualizer);
        this.setupAnalogSense();
        this.setupKeyLayoutEditor();
        this._setupPreviewZoomAndGrid();
        this._setupSidebarToggles();
        this.updateState();
        this._unxddThePlugin();
        this._setupModeChoiceModal();
    }

    async _prefillHostedWsAddress() {
        const addressEl = document.getElementById("wsaddress");
        const portEl = document.getElementById("wsport");
        
        if (!addressEl || !portEl) return;
        if (window.location.hostname) addressEl.value = window.location.hostname;
        
        try {
            const res = await fetch("ws_config", { cache: "no-store" });
            
            if (res.ok) {
                const { port } = await res.json();
                if (Number.isInteger(port) && port > 0) portEl.value = String(port);
            }
        } catch {}
        this.updateState();
    }

    _unxddThePlugin() {
        const style = document.createElement("style");
        style.textContent = `
            .cfg-mode-gated {
                flex: 1;
                display: flex;
                position: relative;
            }

            .cfg-unreleased-title {
                position: absolute;
                bottom: 100%;
                left: 0;
                right: 0;
                margin-bottom: 4px;
                text-align: center;
                font-size: 11px;
                color: var(--red);
                text-transform: uppercase;
                letter-spacing: 0.08em;
            }

            .cfg-mode-btn:disabled {
                cursor: not-allowed;
                opacity: 0.4;
                filter: grayscale(1);
            }

            .cfg-mode-btn:disabled:hover {
                background: var(--bg);
                color: var(--text);
            }

            .cs-tabs .label.cfg-unreleased,
            .cs-tabs .panel.cfg-unreleased > :not(.cfg-unreleased-note) {
                opacity: 0.55;
                filter: grayscale(1);
            }

            .cfg-unreleased-note {
                margin: 0 0 10px;
            }
        `;
        document.head.appendChild(style);

        const choiceBtn = document.getElementById("cfgModeChoicePlugin");
        
        if (choiceBtn) {
            choiceBtn.disabled = true;
            choiceBtn.title = "the obs plugin hasnt been released yet";
            const gate = document.createElement("div");
            gate.className = "cfg-mode-gated";
            const gateTitle = document.createElement("span");
            gateTitle.className = "cfg-unreleased-title";
            gateTitle.textContent = "unreleased";
            choiceBtn.replaceWith(gate);
            gate.append(gateTitle, choiceBtn);
        }

        const tabLabel = document.querySelector('label[for="cfgConnTab_plugin"]');
        const panel = tabLabel?.nextElementSibling;
        tabLabel?.classList.add("cfg-unreleased");
        
        if (panel?.classList.contains("panel")) {
            panel.classList.add("cfg-unreleased");
            const warning = document.createElement("blockquote");
            warning.className = "note note--red cfg-unreleased-note";
            warning.textContent = "the obs plugin has not been released yet.. this is only for nightly testers";
            panel.prepend(warning);
        }
    }

    _setupModeChoiceModal() {
        if (LOCAL_INSTANCE) return;

        const STORAGE_KEY = "io_cfg_mode_choice";
        const modal = document.getElementById("cfgModeModal");
        if (!modal) return;

        const applyChoice = (choice) => {
            const tab = document.getElementById(choice === "plugin" ? "cfgConnTab_plugin" : "cfgConnTab_web");
            if (tab) tab.checked = true;
        };

        const remembered = localStorage.getItem(STORAGE_KEY);
        if (remembered === "plugin" || remembered === "web") {
            applyChoice(remembered);
            return;
        }

        const descriptions = {
            plugin: {
                summary: "renders natively inside obs using a plugin",
                pros: ["better performance", "runs inside your OBS process"],
                cons: ["no dual pc support", "no auto-updater (configurator may have newer features than the plugin)"],
            },
            web: {
                summary: "displays via obs's browser source (or any web browser)",
                pros: ["works anywhere a browser does", "dual pc support", "auto-updater"],
                cons: ["requires the standalone websocket server app", "worse performance due to browser overhead", "websocket round trip may make the overlay display slightly behind your actual input"],
            },
        };

        const renderList = (items, cls) => items.length
            ? `<ul class="cfg-mode-list ${cls}">${items.map(i => `<li>${i}</li>`).join("")}</ul>`
            : "";

        const descEl = document.getElementById("cfgModeDesc");
        const buttons = modal.querySelectorAll(".cfg-mode-btn");
        const rememberEl = document.getElementById("cfgModeRemember");

        const showDesc = (choice) => {
            if (!descEl) return;
            const d = descriptions[choice];
            descEl.innerHTML = d
                ? `<p class="cfg-mode-summary">${d.summary}</p>${renderList(d.pros, "cfg-mode-pros")}${renderList(d.cons, "cfg-mode-cons")}`
                : "";
        };

        buttons.forEach(btn => {
            const choice = btn.dataset.choice;
            btn.addEventListener("mouseenter", () => showDesc(choice));
            btn.addEventListener("focus", () => showDesc(choice));
            btn.addEventListener("click", () => {
                if (rememberEl?.checked) localStorage.setItem(STORAGE_KEY, choice);
                applyChoice(choice);
                modal.hidden = true;
            });
        });

        showDesc(document.getElementById("cfgModeChoicePlugin")?.disabled ? "web" : "plugin"); //REMINDER showDesc("plugin"); after plugin release
        modal.hidden = false;
    }

    applyDefaultSettings() {
        this.applySettings({
            wsaddress: "localhost", wsport: "4455",
            key_glow_color: "#5cf67d", key_inactive_font_color: "#808080",
            key_inactive_bg_color: "#1a1a1ad1", key_active_bg_color: "#47bd61",
            key_outline_color: "#4f4f4f", key_active_font_color: "#ffffff",
            key_glow_radius: "40", key_border_radius_idle: "10", key_border_radius_pressed: "10",
            key_press_scale: "110", key_animation_speed: "300",
            key_font_family: "ArialPixel",
            hide_mouse: false, scroll_hide_combo: false, key_bold_font: true,
            key_gap_scale: "100",
            key_outline_width_pressed: "3", key_outline_width_idle: "2",
            analog_display_mode: "fill", analog_smoothing: false, analog_legend_fill_mode: "inverting", analog_force_disable: false,
            gamepad_deadzone: "3",
            gamepad_invert_x: false,
            gamepad_invert_y: false,
            gamepad_no_cef: true,
            mouse_trail_sensitivity: "100",
            mouse_trail_fade_duration: "600",
            mouse_trail_mode: "wrap",
            mouse_trail_length: "150",
            mouse_trail_highlight_m1: true,
            mouse_pad_texture_url: "",
            mouse_pad_texture_zoom: "1",
            mouse_pad_texture_opacity: "1",
            mouse_show_distance: true,
            mouse_distance_dpi: "400",
            mouse_reset_distance_after_fade: false,
        });
        if (this.keyLayoutParser) {
            this.keyLayoutMode = true;
            this.keyLayoutDefs = this._buildDefaultKeyLayoutDefs();
            this._resetKlEditorState();
            this._syncKeyLayoutEditorUI();
        }
    }

    getCurrentSettings() {
        const get = (id) => document.getElementById(id);
        const val = (id) => get(id)?.value ?? "";
        const chk = (id) => get(id)?.checked ?? false;

        return {
            wsaddress: val("wsaddress") || "localhost",
            wsport: val("wsport") || "4455",
            wsauth: val("wsauth"),
            key_glow_color: val("key_glow_colorhex"),
            key_inactive_font_color: val("key_inactive_font_colorhex"),
            key_inactive_bg_color: val("key_inactive_bg_colorhex"),
            key_active_bg_color: val("key_active_bg_colorhex"),
            key_outline_color: val("key_outline_colorhex"),
            key_active_font_color: val("key_active_font_colorhex"),
            key_glow_radius: val("key_glow_radius"),
            key_border_radius_idle: val("key_border_radius_idle"),
            key_border_radius_pressed: val("key_border_radius_pressed"),
            key_press_scale: val("key_press_scale"),
            key_animation_speed: val("key_animation_speed"),
            key_font_family: this._getFontFamily(),
            hide_mouse: chk("hide_mouse"),
            scroll_hide_combo: chk("scroll_hide_combo"),
            key_bold_font: chk("key_bold_font"),
            key_gap_scale: val("key_gap_scale") || "100",
            key_outline_width_pressed: val("key_outline_width_pressed") || "2",
            key_outline_width_idle: val("key_outline_width_idle") || "2",
            analog_display_mode: val("analog_display_mode") || "fill",
            analog_smoothing: chk("analog_smoothing"),
            analog_legend_fill_mode: val("analog_legend_fill_mode") || "inverting",
            analog_force_disable: chk("analog_force_disable"),
            gamepad_deadzone: val("gamepad_deadzone") || "3",
            gamepad_invert_x: chk("gamepad_invert_x"),
            gamepad_invert_y: chk("gamepad_invert_y"),
            gamepad_no_cef: chk("gamepad_no_cef"),
            mouse_trail_sensitivity: val("mouse_trail_sensitivity") || "100",
            mouse_trail_fade_duration: val("mouse_trail_fade_duration") !== "" ? val("mouse_trail_fade_duration") : "600",
            mouse_trail_mode: val("mouse_trail_mode") || "wrap",
            mouse_trail_length: val("mouse_trail_length") || "150",
            mouse_trail_highlight_m1: chk("mouse_trail_highlight_m1"),
            mouse_pad_texture_url: val("mouse_pad_texture_url"),
            mouse_pad_texture_zoom: val("mouse_pad_texture_zoom") || "1",
            mouse_pad_texture_opacity: val("mouse_pad_texture_opacity") || "1",
            mouse_show_distance: chk("mouse_show_distance"),
            mouse_distance_dpi: val("mouse_distance_dpi") || "400",
            mouse_reset_distance_after_fade: chk("mouse_reset_distance_after_fade"),
            keyLayout: this._getKeyLayoutParam(),
        };
    }

    _getFontFamily() {
        const select = document.getElementById("key_font_family");
        if (select?.value === "__custom__") return document.getElementById("key_font_family_custom")?.value.trim() ?? "";
        return select?.value ?? "";
    }

    _applyFontFamily(value) {
        const select = document.getElementById("key_font_family");
        const custom = document.getElementById("key_font_family_custom");
        if (!select) return;
        value = value ?? "";
        const known = [...select.options].some(o => o.value === value && o.value !== "__custom__");
        if (known || !value) {
            select.value = value;
        } else {
            select.value = "__custom__";
            if (custom) custom.value = value;
        }
        this._syncCustomFontOption();
    }

    _syncCustomFontOption() {
        const select = document.getElementById("key_font_family");
        const custom = document.getElementById("key_font_family_custom");
        if (!select || !custom) return;
        custom.style.display = select.value === "__custom__" ? "" : "none";
    }

    _getKeyLayoutParam() {
        if (!this.keyLayoutMode || !this.keyLayoutParser) return null;
        if (!this.keyLayoutDefs.length) return "[]";
        const tuples = this.keyLayoutParser.serializeAll(this.keyLayoutDefs);
        return JSON.stringify(tuples);
    }

    updateSliderLabel(input) {
        const label = document.getElementById(input.id + "value");
        if (!label) return;

        const id = input.id;
        if (id === "key_outline_width_pressed" || id === "key_outline_width_idle") {
            label.textContent = input.value + "px"; return;
        }
        if (id === "mouse_trail_sensitivity") {
            label.textContent = (input.value / 100).toFixed(1) + "x"; return;
        }
        if (id === "mouse_trail_fade_duration") {
            label.textContent = input.value + "ms"; return;
        }
        if (id === "mouse_trail_length") {
            label.textContent = input.value + "pts"; return;
        }
        if (id === "mouse_distance_dpi") {
            label.textContent = input.value + " DPI"; return;
        }

        let suffix = "", val = input.value;
        if (id.includes("radius")) suffix = "px";
        else if (id === "key_gap_scale") suffix = "%";
        else if (id.includes("scale")) { suffix = "x"; val = id === "key_press_scale" ? (val / 100).toFixed(2) : (val / 100).toFixed(1); }
        else if (id === "opacity" || id.includes("speed") || id.includes("deadzone")) suffix = "%";

        label.textContent = val + suffix;
    }

    applySettings(settings) {
        if (!settings) return;

        const applyValue = (id, value) => {
            const el = document.getElementById(id);
            if (!el) return;

            if (el.type === "checkbox") {
                el.checked = value === "true" || value === "1" || value === true;
                el.dispatchEvent(new Event("change", { bubbles: true }));
            } else {
                el.value = value ?? "";

                if (id.includes("colorhex")) {
                    const pickr = this.pickrInstances[id.replace("hex", "")];
                    if (pickr && value) { try { pickr.setColor(value, true); } catch { /* ignore */ } }
                }

                if (el.type === "range") {
                    this.updateSliderLabel(el);
                    el.dispatchEvent(new Event("input", { bubbles: true }));
                }
            }
        };

        applyValue("wsaddress", settings.wsaddress);
        applyValue("wsport", settings.wsport);
        applyValue("key_glow_colorhex", settings.key_glow_color);
        applyValue("key_inactive_font_colorhex", settings.key_inactive_font_color);
        applyValue("key_inactive_bg_colorhex", settings.key_inactive_bg_color);
        applyValue("key_active_bg_colorhex", settings.key_active_bg_color);
        applyValue("key_outline_colorhex", settings.key_outline_color);
        applyValue("key_active_font_colorhex", settings.key_active_font_color);
        applyValue("key_glow_radius", settings.key_glow_radius);
        applyValue("key_border_radius_idle", settings.key_border_radius_idle);
        applyValue("key_border_radius_pressed", settings.key_border_radius_pressed ?? settings.key_border_radius_idle);
        applyValue("key_press_scale", settings.key_press_scale);
        applyValue("key_animation_speed", settings.key_animation_speed);
        this._applyFontFamily(settings.key_font_family);
        applyValue("hide_mouse", settings.hide_mouse);
        applyValue("scroll_hide_combo", settings.scroll_hide_combo);
        applyValue("key_bold_font", settings.key_bold_font);
        applyValue("key_outline_width_pressed", settings.key_outline_width_pressed ?? "2");
        applyValue("key_outline_width_idle", settings.key_outline_width_idle ?? "2");
        applyValue("key_gap_scale", settings.key_gap_scale);
        applyValue("analog_display_mode", settings.analog_display_mode ?? "fill");
        applyValue("analog_smoothing", settings.analog_smoothing ?? false);
        applyValue("analog_legend_fill_mode", settings.analog_legend_fill_mode);
        applyValue("analog_force_disable", settings.analog_force_disable);
        applyValue("gamepad_deadzone", settings.gamepad_deadzone ?? "3");
        applyValue("gamepad_invert_x", settings.gamepad_invert_x ?? false);
        applyValue("gamepad_invert_y", settings.gamepad_invert_y ?? false);
        applyValue("gamepad_no_cef", settings.gamepad_no_cef ?? false);
        applyValue("mouse_trail_sensitivity", settings.mouse_trail_sensitivity ?? "100");
        applyValue("mouse_trail_fade_duration", settings.mouse_trail_fade_duration ?? "600");
        applyValue("mouse_trail_mode", settings.mouse_trail_mode ?? "wrap");
        applyValue("mouse_trail_length", settings.mouse_trail_length ?? "150");
        applyValue("mouse_trail_highlight_m1", settings.mouse_trail_highlight_m1 ?? false);
        applyValue("mouse_pad_texture_url", settings.mouse_pad_texture_url ?? "");
        applyValue("mouse_pad_texture_zoom", settings.mouse_pad_texture_zoom ?? "1");
        applyValue("mouse_pad_texture_opacity", settings.mouse_pad_texture_opacity ?? "1");
        applyValue("mouse_show_distance", settings.mouse_show_distance ?? false);
        applyValue("mouse_distance_dpi", settings.mouse_distance_dpi ?? "400");
        applyValue("mouse_reset_distance_after_fade", settings.mouse_reset_distance_after_fade ?? false);
    }

    updateState(settings = null) {
        if (!settings) settings = this.getCurrentSettings();
        this.visualizer.applyStyles(settings, true);

        const THROTTLE_MS = 100;
        const now = performance.now();
        this.rebuildPending = settings;

        clearTimeout(this.rebuildThrottleTimer);
        this.rebuildThrottleTimer = setTimeout(() => {
            this.visualizer.rebuildInterface(this.rebuildPending);
            this.rebuildLastFired = performance.now();
            this.rebuildPending = null;
            if (this.keyLayoutMode) {
                requestAnimationFrame(() => {
                    this._attachKeyLayoutDragHandles();
                    this._renderKeyLayoutList();
                });
            }
        }, Math.max(0, THROTTLE_MS - (now - this.rebuildLastFired)));

        clearTimeout(this.urlDebounceTimer);
        this.urlDebounceTimer = setTimeout(() => {
            this.updateGeneratedLink(settings);
            this._syncPresetSelects();
        }, 250);
    }

    updateGeneratedLink(settings) {
        const paramsString = this.urlManager.buildURLParams(settings);
        const safeSettings = { ...settings, wsauth: "" };
        const safeParamsString = this.urlManager.buildURLParams(safeSettings);
        const base = `${window.location.origin}${window.location.pathname}`;
        const wsParam = `ws=${settings.wsaddress || "localhost"}:${settings.wsport || "4455"}`;
        const linkInput = document.getElementById("generatedlink");

        const compressed = this.urlManager.compressSettings(paramsString);
        const safeCompressed = this.urlManager.compressSettings(safeParamsString);
        if (compressed) {
            window.history.replaceState({}, "", `${base}?cfg=${safeCompressed}`);
            linkInput.value = `${base}?cfg=${compressed}&${wsParam}`;

            console.log(`compressed params: ${compressed}`);
            console.log(`uncompressed params: ${paramsString}`);
        } else {
            window.history.replaceState({}, "", `${base}?${safeParamsString}`);
            linkInput.value = `${base}?${paramsString}&${wsParam}`;

            console.log(`uncompressed params: ${safeParamsString}`);
        }

        const container = linkInput.closest(".link-container") || document.querySelector(".link-container");
        container.classList.add("hint");
        setTimeout(() => container.classList.remove("hint"), 1000);

        const authWarning = document.getElementById("authwarning");

        const hasAuth = !!(settings.wsauth && settings.wsauth.trim());
        if (authWarning) authWarning.style.display = hasAuth ? "" : "none";
    }

    loadSettingsFromLink(fromCurrentUrl = false) {
        const linkInput = document.getElementById("generatedlink");
        const loadBtn = document.getElementById("loadbtn");
        const flash = (msg) => flashBtn(loadBtn, msg, "⟳ load url");

        let urlString = fromCurrentUrl === true ? window.location.href : linkInput.value;
        if (!urlString?.trim()) { flash("empty"); return; }
        if (!urlString.startsWith("http")) urlString = window.location.origin + urlString;

        try {
            const url = new URL(urlString);
            const params = url.searchParams;
            const settings = {};

            let wsAddress = "localhost", wsPort = "4455";
            if (params.has("ws")) {
                const ws = params.get("ws").split(":");
                wsAddress = ws[0] || "localhost";
                wsPort = ws[1] || "4455";
            }

            const sourceParams = params.has("cfg")
                ? (() => {
                    const dec = this.urlManager.decompressSettings(params.get("cfg"));
                    if (!dec) { flash("decompress error"); return null; }
                    return new URLSearchParams(dec);
                })()
                : params;

            if (!sourceParams) return;

            for (const key of sourceParams.keys()) {
                if (key === "ws") continue;
                let value = sourceParams.get(key);
                if (value == null || value === "") continue;
                const currentKey = LEGACY_TO_CURRENT[key] ?? key;
                if (currentKey.includes("color")) value = this.utils.normalizeColorValue(value);
                settings[currentKey] = value;
            }

            settings.wsaddress = wsAddress;
            settings.wsport = wsPort;
            if (!settings.analog_legend_fill_mode) settings.analog_legend_fill_mode = "fading";
            if (settings.analog_force_disable == null) settings.analog_force_disable = false;

            if (!Object.keys(settings).length) { flash("no params"); return; }

            const klParam = sourceParams.get("keyLayout") || params.get("keyLayout");
            if (klParam && this.keyLayoutParser) {
                let tuples = this.keyLayoutParser.decompressTuples(klParam);
                if (!tuples) { try { tuples = JSON.parse(klParam); } catch { tuples = null; } }
                if (tuples) {
                    this.keyLayoutDefs = this.keyLayoutParser.parseAll(tuples);
                    this._resetKlEditorState();
                    this.keyLayoutMode = true;
                    settings.keyLayout = this._getKeyLayoutParam();
                    this._syncKeyLayoutEditorUI();
                }
            } else if (this.keyLayoutParser) {
                const converted = this._convertRowsToKeyLayout(settings);
                this.keyLayoutDefs = converted.length ? converted : this._buildDefaultKeyLayoutDefs();
                this._resetKlEditorState();
                this.keyLayoutMode = true;
                this._syncKeyLayoutEditorUI();
            }

            this.applySettings(settings);
            this.updateState();
            flash("loaded");
        } catch {
            flashBtn(loadBtn, "error", "⟳ load url");
        }
    }

    initPickrColorInput(pickrId, defaultColor) {
        const pickrEl = document.getElementById(pickrId);
        const hexInput = document.getElementById(pickrId + "hex");
        if (!pickrEl || !hexInput) return;

        const pickr = Pickr.create({
            el: pickrEl, theme: "classic",
            default: hexInput.value || defaultColor,
            components: {
                preview: true, opacity: true, hue: true,
                interaction: { hex: true, rgba: true, hsva: true, input: true, clear: false, save: true }
            },
            strings: { save: "Apply" },
            swatches: []
        });

        this.pickrInstances[pickrId] = pickr;

        pickr.on("change", (color) => {
            hexInput.value = color.toHEXA().toString().toLowerCase();
            pickr.applyColor();
            this.updateState();
        });

        hexInput.addEventListener("input", (e) => {
            let val = e.target.value.toLowerCase().replace(/[^0-9a-f#]/g, "");
            if (!val.startsWith("#")) val = "#" + val;
            if (val.length > 9) val = val.slice(0, 9);
            e.target.value = val;
            if (val.length === 7 || val.length === 9) {
                try { pickr.setColor(val, true); } catch { /* ignore */ }
                this.updateState();
            }
        });

        try { pickr.setColor(hexInput.value || defaultColor, true); } catch { /* ignore */ }
    }

    _setupLinkedSliders() {
        const SHACKLE = 'fill="none" stroke="currentColor" stroke-width="1.5"';

        const LOCK_SVG = `<svg viewBox="0 0 10 12" aria-hidden="true"><path ${SHACKLE} d="M2.75 5.5V3.5a2.25 2.25 0 0 1 4.5 0v2"/><rect x="1" y="5.5" width="8" height="6" fill="currentColor"/></svg>`;

        const UNLOCK_SVG = `<svg viewBox="0 0 10 12" aria-hidden="true"><path ${SHACKLE} d="M2.75 5.5V2.75a2.25 2.25 0 0 1 4.5 0v0.75"/><rect x="1" y="5.5" width="8" height="6" fill="currentColor"/></svg>`;

        const PAIRS = [
            ["key_border_radius_idle", "key_border_radius_pressed"],
            ["key_outline_width_idle", "key_outline_width_pressed"],
        ];

        for (const [idA, idB] of PAIRS) {
            const a = document.getElementById(idA);
            const b = document.getElementById(idB);
            const fieldA = a?.closest(".cfg-slider-field");
            const pair = fieldA?.closest(".cfg-slider-pair");

            if (!a || !b || !pair) continue;

            let locked = true;

            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cfg-link-lock";

            const render = () => {
                btn.innerHTML = locked ? LOCK_SVG : UNLOCK_SVG;
                btn.classList.toggle("cfg-link-lock--on", locked);
                btn.title = locked ? "linked: both sliders move together (click to unlink)" : "unlinked (click to link)";
                btn.setAttribute("aria-pressed", String(locked));
            };

            render();

            btn.addEventListener("click", () => {
                locked = !locked;
                render();
            });

            pair.classList.add("cfg-slider-pair--linked");
            fieldA.after(btn);

            const last = new Map([[a, parseFloat(a.value)], [b, parseFloat(b.value)]]);

            const link = (src, dst) => {
                src.addEventListener("input", (e) => {
                    const prev = last.get(src);
                    const now = parseFloat(src.value);

                    last.set(src, now);

                    if (!locked || !e.isTrusted || Number.isNaN(prev) || Number.isNaN(now)) return;

                    const min = parseFloat(dst.min), max = parseFloat(dst.max);
                    const next = Math.min(max, Math.max(min, parseFloat(dst.value) + (now - prev)));

                    dst.value = String(next);
                    last.set(dst, parseFloat(dst.value));
                    this.updateSliderLabel(dst);
                }, true);
            };

            link(a, b);
            link(b, a);
        }
    }

    setupConfigInputs() {
        this._setupLinkedSliders();
        for (const input of document.querySelectorAll(".config-input")) {
            input.addEventListener("input", () => {
                if (input.type === "range") this.updateSliderLabel(input);
                else if (input.classList.contains("color-hex-input")) return;
                this.updateState();
            });
        }

        document.querySelectorAll("input[name='cfgConnTab']").forEach(tab =>
            tab.addEventListener("change", () => {
                this.updateState();
            }));

        const fontSelect = document.getElementById("key_font_family");
        fontSelect?.addEventListener("input", () => {
            this._syncCustomFontOption();
            if (fontSelect.value === "__custom__") document.getElementById("key_font_family_custom")?.focus();
        });
        this._syncCustomFontOption();

        const wsauthEl = document.getElementById("wsauth");
        const savedAuth = localStorage.getItem("overlay_wsauth");
        if (savedAuth && !wsauthEl.value) wsauthEl.value = savedAuth;
        wsauthEl.addEventListener("input", () => localStorage.setItem("overlay_wsauth", wsauthEl.value));

        const distanceCheckbox = document.getElementById("mouse_show_distance");
        const distanceResetCheckbox = document.getElementById("mouse_reset_distance_after_fade");
        const distanceResetLabel = document.getElementById("mouse_reset_distance_after_fadelabel");
        const dpiSlider = document.getElementById("mouse_distance_dpi");
        const dpiLabel = document.getElementById("mouse_distance_dpivalue");
        const syncDpiState = () => {
            const enabled = distanceCheckbox?.checked ?? false;
            if (dpiSlider) { dpiSlider.disabled = !enabled; dpiSlider.style.opacity = enabled ? "1" : "0.5"; }
            if (dpiLabel) dpiLabel.style.opacity = enabled ? "1" : "0.4";

            if (distanceResetCheckbox) { distanceResetCheckbox.disabled = !enabled; distanceResetCheckbox.style.opacity = enabled ? "1" : "0.5"; }
            if (distanceResetLabel) distanceResetLabel.style.opacity = enabled ? "1" : "0.4";
        };
        distanceCheckbox?.addEventListener("change", syncDpiState);
        syncDpiState();

        const textureBrowseBtn = document.getElementById("mouse_pad_texture_urlBrowseBtn");
        const textureUrlInput = document.getElementById("mouse_pad_texture_url");
        const texturePopup = document.getElementById("mouse_pad_texture_urlFilePopup");
        const textureFileList = document.getElementById("mouse_pad_texture_urlFileList");
        const texturePopupCloseBtn = document.getElementById("mouse_pad_texture_urlFilePopupCloseBtn");
        if (LOCAL_INSTANCE && textureBrowseBtn && textureUrlInput && texturePopup && textureFileList) {
            textureBrowseBtn.style.display = "";

            const closePopup = () => { texturePopup.style.display = "none"; };

            const applyTexturePath = (relPath) => {
                textureUrlInput.value = relPath;
                textureUrlInput.dispatchEvent(new Event("input", { bubbles: true }));
                closePopup();
            };

            const buildFileTree = (paths) => {
                const root = { dirs: new Map(), files: [] };
                for (const path of paths) {
                    const parts = path.split("/");
                    let node = root;
                    for (let i = 0; i < parts.length - 1; i++) {
                        if (!node.dirs.has(parts[i])) node.dirs.set(parts[i], { dirs: new Map(), files: [] });
                        node = node.dirs.get(parts[i]);
                    }
                    node.files.push(parts[parts.length - 1]);
                }
                return root;
            };

            const renderFileTree = (node, pathPrefix, onPick) => {
                const ul = document.createElement("ul");
                for (const [name, child] of [...node.dirs].sort((a, b) => a[0].localeCompare(b[0]))) {
                    const li = document.createElement("li");
                    const details = document.createElement("details");
                    const summary = document.createElement("summary");
                    summary.textContent = name;
                    details.append(summary, renderFileTree(child, pathPrefix ? `${pathPrefix}/${name}` : name, onPick));
                    li.appendChild(details);
                    ul.appendChild(li);
                }
                for (const fileName of [...node.files].sort((a, b) => a.localeCompare(b))) {
                    const fullPath = pathPrefix ? `${pathPrefix}/${fileName}` : fileName;
                    const li = document.createElement("li");
                    const item = document.createElement("div");
                    item.className = "texture-file-picker-item";
                    item.textContent = fileName;
                    item.title = fullPath;
                    item.addEventListener("click", () => onPick(fullPath));
                    li.appendChild(item);
                    ul.appendChild(li);
                }
                return ul;
            };

            const renderSection = (label, paths, onPick) => {
                const li = document.createElement("li");
                const details = document.createElement("details");
                details.open = true;
                const summary = document.createElement("summary");
                summary.textContent = label;
                const count = document.createElement("span");
                count.className = "kl-tree-count";
                count.textContent = `(${paths.length})`;
                summary.appendChild(count);
                details.appendChild(summary);
                if (paths.length === 0) {
                    const empty = document.createElement("div");
                    empty.className = "texture-file-picker-empty";
                    empty.textContent = "empty";
                    details.appendChild(empty);
                } else {
                    details.appendChild(renderFileTree(buildFileTree(paths), "", onPick));
                }
                li.appendChild(details);
                return li;
            };

            textureBrowseBtn.addEventListener("click", async () => {
                textureFileList.innerHTML = "";
                texturePopup.style.display = "flex";

                let data = {};
                try {
                    const res = await fetch("user_mount/");
                    if (res.ok) data = await res.json();
                } catch { /* server unreachable - treat as empty */ }

                const root = document.createElement("ul");
                root.className = "tree-view";
                root.appendChild(renderSection("user_mount/ (local)", data.local ?? [], (relPath) => applyTexturePath(`user_mount/${relPath}`)));
                root.appendChild(renderSection("bundle", data.bundle ?? [], (relPath) => applyTexturePath(relPath)));
                textureFileList.appendChild(root);
            });

            texturePopupCloseBtn?.addEventListener("click", closePopup);
            texturePopup.addEventListener("click", (e) => { if (e.target === texturePopup) closePopup(); });
        }

        document.getElementById("copybtn").addEventListener("click", this.copyLink.bind(this));
        document.getElementById("copysharebtn").addEventListener("click", this.copyShareLink.bind(this));
        document.getElementById("loadbtn").addEventListener("click", this.loadSettingsFromLink.bind(this));

        document.getElementById("exportjsonbtn")?.addEventListener("click", () => this.exportJsonConfig());
        const jsonFileInput = document.getElementById("jsonfileinput");
        document.getElementById("loadjsonbtn")?.addEventListener("click", () => jsonFileInput?.click());
        jsonFileInput?.addEventListener("change", () => {
            const file = jsonFileInput.files?.[0];
            this.loadJsonConfigFile(file);
            jsonFileInput.value = "";
        });

        this._presetSelects = [];
        this._setupPresetSelect({
            selectId: "stylePresets", saveBtnId: "saveStylePreset", deleteBtnId: "deleteStylePreset",
            storageKey: SAVED_STYLES_KEY, builtin: StylePresets.list, what: "style",
            
            apply: (preset) => this.applyStylePreset(preset),
            
            capture: () => {
                const current = this.getCurrentSettings();
                return { settings: Object.fromEntries(StylePresets.keys.map(k => [k, current[k]])) };
            },
            
            normalize: (preset) => StylePresets.keys.map(k => String(preset.settings?.[k] ?? "")).join("\u0000"),
        });
        
        this._setupPresetSelect({
            selectId: "layoutPresets", saveBtnId: "saveLayoutPreset", deleteBtnId: "deleteLayoutPreset",
            storageKey: SAVED_LAYOUTS_KEY, builtin: LayoutPresets.list, what: "layout",
            
            apply: (preset) => this.applyLayoutPreset(preset),
            
            capture: () => this.keyLayoutParser
                ? { keyLayout: this.keyLayoutParser.serializeAll(this.keyLayoutDefs) }
                : null,
            
            normalize: (preset) => this.keyLayoutParser
                ? JSON.stringify(this.keyLayoutParser.serializeAll(this.keyLayoutParser.parseAll(preset.keyLayout ?? [])))
                : "",
        });
        
        this._syncPresetSelects();
    }

    _loadSavedPresets(storageKey) {
        try {
            const list = JSON.parse(localStorage.getItem(storageKey) ?? "[]");
            
            return Array.isArray(list) ? list.filter(p => p && typeof p.name === "string") : [];
        } catch {
            return [];
        }
    }

    _storeSavedPresets(storageKey, list) {
        try {
            localStorage.setItem(storageKey, JSON.stringify(list));
            return true;
        } catch {
            return false;
        }
    }

    _setupPresetSelect({ selectId, saveBtnId, deleteBtnId, storageKey, builtin, what, apply, capture, normalize }) {
        const select = document.getElementById(selectId);
        
        if (!select) return;
        
        const saveBtn = document.getElementById(saveBtnId);
        const deleteBtn = document.getElementById(deleteBtnId);

        const ctl = { select, deleteBtn, saved: [], forms: new Map(), lastValue: "" };
        
        const captureForm = () => {
            const data = capture();
            return data ? normalize(data) : null;
        };
        
        const lookup = (value) => {
            const name = value.slice(2);
            
            if (value.startsWith("b:")) return builtin.find(p => p.name === name) ?? null;
            
            if (value.startsWith("s:")) return ctl.saved.find(p => p.name === name) ?? null;
            
            return null;
        };
        
        const formOf = (value) => {
            if (!ctl.forms.has(value)) {
                const preset = lookup(value);
                let form = null;
                
                try { form = preset ? normalize(preset) : null; } catch { form = null; }
                
                ctl.forms.set(value, form);
            }
            return ctl.forms.get(value);
        };

        const fill = () => {
            ctl.saved = this._loadSavedPresets(storageKey);
            
            for (const key of [...ctl.forms.keys()]) {
                if (key.startsWith("s:") && !ctl.saved.some(p => `s:${p.name}` === key)) ctl.forms.delete(key);
            }
            
            const custom = new Option("custom", "");
            
            custom.hidden = true;
            select.replaceChildren(custom);
            
            const addGroup = (label, presets, prefix) => {
                if (!presets.length) return;
                const group = document.createElement("optgroup");
                group.label = label;
                presets.forEach(p => group.appendChild(new Option(p.name, `${prefix}${p.name}`)));
                select.appendChild(group);
            };
            
            addGroup("presets", builtin, "b:");
            addGroup("saved", ctl.saved, "s:");
        };

        ctl.sync = () => {
            let current;
            
            try { current = captureForm(); } catch { current = null; }
            
            let value = "";
            
            if (current !== null) {
                const candidates = [ctl.lastValue, ...ctl.saved.map(p => `s:${p.name}`), ...builtin.map(p => `b:${p.name}`)];
                value = candidates.find(v => v && lookup(v) && formOf(v) === current) ?? "";
            }
            
            select.value = value;
            
            if (deleteBtn) deleteBtn.disabled = !value.startsWith("s:");
        };

        const remember = (value) => {
            ctl.lastValue = value;
            try { ctl.forms.set(value, captureForm()); } catch { /* falls back to the normalized preset */ }
            ctl.sync();
        };

        fill();
        this._presetSelects.push(ctl);

        select.addEventListener("change", () => {
            const value = select.value;
            const preset = lookup(value);
            if (!preset) return;
            apply(preset);
            remember(value);
        });

        saveBtn?.addEventListener("click", () => {
            const shown = select.value.startsWith("s:") ? select.value.slice(2) : "";
            
            this._openPresetPopup({
                anchor: saveBtn,
                title: `save ${what} as`,
                initialName: shown,
                
                confirmLabel: (name) => ctl.saved.some(p => p.name === name) ? "overwrite" : "save",
                
                onConfirm: (name) => {
                    const data = capture();
                    if (!data) return false;
                    const saved = this._loadSavedPresets(storageKey);
                    const preset = { name, ...data };
                    const idx = saved.findIndex(p => p.name === name);
                    if (idx >= 0) saved[idx] = preset; else saved.push(preset);
                    if (!this._storeSavedPresets(storageKey, saved)) return false;
                    ctl.forms.delete(`s:${name}`);
                    fill();
                    remember(`s:${name}`);
                    return true;
                },
                
                errorText: `couldn't save ${what}`,
            });
        });

        deleteBtn?.addEventListener("click", () => {
            const value = select.value;
            
            if (!value.startsWith("s:")) return;
            
            const name = value.slice(2);
            
            this._openPresetPopup({
                anchor: deleteBtn,
                title: `delete saved ${what} "${name}"?`,
                
                confirmLabel: () => "delete",
                
                onConfirm: () => {
                    const saved = this._loadSavedPresets(storageKey).filter(p => p.name !== name);
                    if (!this._storeSavedPresets(storageKey, saved)) return false;
                    if (ctl.lastValue === value) ctl.lastValue = "";
                    fill();
                    ctl.sync();
                    return true;
                },
                
                errorText: `couldn't delete ${what}`,
            });
        });
    }

    _syncPresetSelects() {
        for (const ctl of this._presetSelects ?? []) ctl.sync();
    }

    _openPresetPopup({ anchor, title, initialName, confirmLabel, onConfirm, errorText }) {
        this._closePresetPopup?.();
        const askName = initialName !== undefined;

        const popup = document.createElement("div");
        popup.className = "cfg-save-popup";
        const label = document.createElement("label");
        label.className = "cfg-label";
        label.textContent = title;
        popup.appendChild(label);

        let input = null;
        
        if (askName) {
            input = document.createElement("input");
            input.className = "cfg-input";
            input.type = "text";
            input.maxLength = 60;
            input.placeholder = "name";
            input.value = initialName;
            label.htmlFor = input.id = "cfgPresetPopupName";
            popup.appendChild(input);
        }

        const buttons = document.createElement("div");
        buttons.className = "popup-buttons";
        const okBtn = document.createElement("button");
        okBtn.className = "cfg-btn";
        okBtn.type = "button";
        const cancelBtn = document.createElement("button");
        cancelBtn.className = "cfg-btn";
        cancelBtn.type = "button";
        cancelBtn.textContent = "cancel";
        buttons.append(okBtn, cancelBtn);
        popup.appendChild(buttons);
        document.body.appendChild(popup);

        const rect = anchor.getBoundingClientRect();
        const left = Math.min(rect.right - popup.offsetWidth, window.innerWidth - popup.offsetWidth - 8);
        let top = rect.bottom + 4;
        
        if (top + popup.offsetHeight > window.innerHeight - 8) top = rect.top - popup.offsetHeight - 4;
        
        popup.style.left = `${Math.max(8, left)}px`;
        popup.style.top = `${Math.max(8, top)}px`;

        const name = () => input?.value.trim() ?? "";
        
        const refresh = () => {
            okBtn.disabled = askName && !name();
            okBtn.textContent = confirmLabel(name());
        };
        
        refresh();

        const close = () => {
            popup.remove();
            document.removeEventListener("pointerdown", onOutside, true);
            document.removeEventListener("keydown", onKey, true);
            this._closePresetPopup = null;
        };
        
        const onOutside = (e) => { if (!popup.contains(e.target) && e.target !== anchor) close(); };
        const submit = () => {
            if (askName && !name()) return;
            if (onConfirm(name())) close();
            else label.textContent = errorText;
        };
        
        const onKey = (e) => {
            if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); submit(); }
            else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); }
            else if (input && e.target === input) e.stopPropagation();
        };

        input?.addEventListener("input", refresh);
        okBtn.addEventListener("click", submit);
        cancelBtn.addEventListener("click", close);
        document.addEventListener("pointerdown", onOutside, true);
        document.addEventListener("keydown", onKey, true);
        this._closePresetPopup = close;
        
        if (input) { input.focus(); input.select(); } else okBtn.focus();
    }

    applyStylePreset(preset) {
        this.applySettings({ ...this.getCurrentSettings(), ...preset.settings });
        this.updateState();
    }

    applyLayoutPreset(preset) {
        if (!this.keyLayoutParser) return;
        this.keyLayoutDefs = this.keyLayoutParser.parseAll(preset.keyLayout);
        this._resetKlEditorState();
        this.keyLayoutMode = true;
        this._syncKeyLayoutEditorUI();
        this.updateState();
    }

    setupPreviewInputListeners() {
        document.addEventListener("keydown", e => this.handlePreviewInput(e, "key_pressed"), { capture: true });
        document.addEventListener("keyup", e => this.handlePreviewInput(e, "key_released"), { capture: true });
        document.addEventListener("mousedown", e => this.handlePreviewInput(e, "mouse_pressed"));
        document.addEventListener("mouseup", e => this.handlePreviewInput(e, "mouse_released"));
        document.addEventListener("wheel", e => this.handlePreviewInput(e, "mouse_wheel"), { passive: true });
        document.addEventListener("mousemove", e => this.handlePreviewInput(e, "mouse_moved"));
    }

    handlePreviewInput(event, type) {
        const els = this.visualizer.previewElements;
        if (!els) return;

        if (type === "key_pressed" || type === "key_released") {
            const isTyping = event.target.matches("input[type='text'], input[type='number'], textarea, .color-hex-input, .kl-inline-label-edit, .kl-tree-attr-input");
            let keyName = KEY_CODES.byBrowsercode(event.code.toLowerCase())?.codename;
            let elements = els.keyElements.get(keyName);

            if (!elements && event.key) {
                const label = event.key.toUpperCase();
                for (const [k, elList] of els.keyElements) {
                    if (elList.some(el => el.textContent === label)) { keyName = k; elements = elList; break; }
                }
            }

            const isPress = type === "key_pressed";

            if (keyName && (!isTyping || !isPress)) this.visualizer.noteInput(keyName, isPress);
            if (elements?.length) {
                for (const el of elements) this.visualizer.updateElementState(el, keyName, isPress, this.visualizer.activeKeys);
                if (!isTyping || keyName === "key_tab" || keyName === "key_escape") event.preventDefault();
            }
        } else if (type === "mouse_pressed" || type === "mouse_released") {
            const btnName = MOUSE_CODES.byBrowsercode(event.button)?.codename;
            if (!btnName) return;
            //track this always regardless of m1 key being in custom layout row or not for now TODO: add conditions for mouse_pad and trail highlight being there
            const isPress = type === "mouse_pressed";
            if (isPress) this.visualizer.activeMouseButtons.add(btnName);
            else this.visualizer.activeMouseButtons.delete(btnName);
            this.visualizer.noteInput(btnName, isPress);
            const elements = els.mouseElements.get(btnName);
            if (elements?.length) {
                for (const el of elements) this.visualizer.updateElementState(el, btnName, isPress, this.visualizer.activeMouseButtons);
            }
        } else if (type === "mouse_wheel") {
            this.visualizer.noteScroll(Math.sign(event.deltaY));
            if (els.scrollDisplays?.length) this.visualizer.handleScroll(Math.sign(event.deltaY));
        } else if (type === "mouse_moved") {
            if (this.visualizer.mousePadCanvas)
                this.visualizer.handleMouseMove(event.movementX, event.movementY);
        }
    }

    setupBackgroundVideo() {
        const video = document.getElementById("bgvideo");
        const source = document.getElementById("bgsource");
        if (video && source) {
            source.src = `./media/preview_gameplay${Math.floor(Math.random() * 2) + 1}.mp4`;
            video.load();
            video.play();
        }
    }

    setupCheatSheetToggle() {
        for (const details of document.querySelectorAll(".fullscreen-details")) {
            const closeBtn = details.querySelector(".close-btn");
            if (!closeBtn) continue;
            closeBtn.addEventListener("click", (e) => { e.preventDefault(); details.open = false; });
            const update = () => { closeBtn.style.display = details.open ? "block" : "none"; };
            update();
            details.addEventListener("toggle", update);
        }
    }

    async copyLink() {
        const linkInput = document.getElementById("generatedlink");
        const copyBtn = document.getElementById("copybtn");
        try {
            await navigator.clipboard.writeText(linkInput.value);
        } catch {
            linkInput.select();
            document.execCommand("copy");
        }
        flashBtn(copyBtn, "copied", "⎘ copy url");
    }

    async copyShareLink() {
        const shareBtn = document.getElementById("copysharebtn");
        try {
            const settings = this.getCurrentSettings();
            const shareSettings = { ...settings, wsauth: "" };
            const paramsString = this.urlManager.buildURLParams(shareSettings);
            const compressed = this.urlManager.compressSettings(paramsString);
            const base = `${window.location.origin}${window.location.pathname}`;
            const shareUrl = compressed
                ? `${base}?cfg=${compressed}`
                : `${base}?${paramsString}`;
            try {
                await navigator.clipboard.writeText(shareUrl);
            } catch {
                const tmp = document.createElement("textarea");
                tmp.value = shareUrl;
                document.body.appendChild(tmp);
                tmp.select();
                document.execCommand("copy");
                document.body.removeChild(tmp);
            }
            flashBtn(shareBtn, "copied share link!", "share");
        } catch {
            flashBtn(shareBtn, "error", "share");
        }
    }

    getPluginConfig() {
        const { wsaddress, wsport, wsauth, keyLayout, hide_mouse, gamepad_no_cef, ...rest } = this.getCurrentSettings();
        return {
            ...rest,
            keyLayout: this.keyLayoutMode && this.keyLayoutParser ? this.keyLayoutParser.serializeAll(this.keyLayoutDefs) : [],
        };
    }

    exportJsonConfig() {
        const btn = document.getElementById("exportjsonbtn");
        try {
            const config = this.getPluginConfig();
            const blob = new Blob([JSON.stringify(config, null, 2)], { type: "application/json" });
            const url = URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = url;
            a.download = "input-overlay-config.json";
            document.body.appendChild(a);
            a.click();
            document.body.removeChild(a);
            URL.revokeObjectURL(url);
            flashBtn(btn, "exported!", "⭳ export config file");
        } catch {
            flashBtn(btn, "error", "⭳ export config file");
        }
    }

    async loadJsonConfigFile(file) {
        const btn = document.getElementById("loadjsonbtn");
        const flash = (msg) => flashBtn(btn, msg, "⟳ load json");
        if (!file) return;

        try {
            const json = JSON.parse(await file.text());
            const current = this.getCurrentSettings();
            const settings = { ...json, wsaddress: current.wsaddress, wsport: current.wsport, wsauth: current.wsauth };
            delete settings.keyLayout;

            if (Array.isArray(json.keyLayout) && this.keyLayoutParser) {
                this.keyLayoutDefs = this.keyLayoutParser.parseAll(json.keyLayout);
                this._resetKlEditorState();
                this.keyLayoutMode = true;
                settings.keyLayout = this._getKeyLayoutParam();
                this._syncKeyLayoutEditorUI();
            }

            this.applySettings(settings);
            this.updateState();
            flash("loaded");
        } catch {
            flash("error");
        }
    }

    setupAnalogSense() {
        if (typeof window.analogsense === "undefined") return;

        const btn = document.getElementById("analogconnectbtn");
        if (!btn) return;

        this.analogSenseActiveKeys = new Set();
        this.analogSensePrevDepths = {};

        const DIGITAL_THRESHOLD = 0.01;

        const handleAnalogReport = (activeKeys) => {
            const viz = this.visualizer;
            if (!viz.previewElements) return;
            if (document.getElementById("analog_force_disable")?.checked) return;

            const currentScancodes = new Set(activeKeys.map(k => String(k.scancode)));

            for (const { scancode, value } of activeKeys) {
                const rawKeyName = KEY_CODES.byHidcode(scancode)?.codename;
                if (!rawKeyName) continue;

                const keyElements = viz.previewElements.keyElements;
                if (!viz.forceDisableAnalog) {
                    viz.setAnalogDepthTarget(rawKeyName, value);
                }

                const wasAbove = (this.analogSensePrevDepths[scancode] ?? 0) >= DIGITAL_THRESHOLD;
                const isAbove = value >= DIGITAL_THRESHOLD;

                if (isAbove !== wasAbove) {
                    const elements = keyElements.get(rawKeyName);
                    if (elements) for (const el of elements) viz.updateElementState(el, rawKeyName, isAbove, viz.activeKeys);
                    if (isAbove) this.analogSenseActiveKeys.add(scancode);
                    else this.analogSenseActiveKeys.delete(scancode);
                }

                this.analogSensePrevDepths[scancode] = value;
            }

            for (const scancode of this.analogSenseActiveKeys) {
                if (currentScancodes.has(String(scancode))) continue;
                const rawKeyName2 = KEY_CODES.byHidcode(scancode)?.codename;
                if (rawKeyName2) {
                    const kels = viz.previewElements.keyElements;
                    if ((this.analogSensePrevDepths[scancode] ?? 0) >= DIGITAL_THRESHOLD) {
                        const elements = kels.get(rawKeyName2);
                        if (elements) for (const el of elements) viz.updateElementState(el, rawKeyName2, false, viz.activeKeys);
                    }
                    viz.setAnalogDepthTarget(rawKeyName2, 0);
                }
                delete this.analogSensePrevDepths[scancode];
                this.analogSenseActiveKeys.delete(scancode);
            }
        };

        const setConnected = (name) => {
            btn.textContent = `● ${name}`;
        };

        const connectDevice = async (provider) => {
            this.analogSenseProvider?.stopListening();
            this.analogSenseProvider = provider;
            provider.startListening(handleAnalogReport);
            setConnected(provider.getProductName());
        };

        analogsense.getDevices().then(devices => { if (devices.length) connectDevice(devices[0]); });

        btn.addEventListener("click", async () => {
            try {
                const device = await analogsense.requestDevice();
                if (device) await connectDevice(device);
                else btn.textContent = "no device found";
            } catch (e) {
                if (e.name !== "SecurityError") btn.textContent = `error: ${e.message}`;
            }
        });
    }

    setupKeyLayoutEditor() {
        if (!this.keyLayoutParser) return;

        const klEditor = document.getElementById("klEditor");
        const klAddBtn = document.getElementById("klAddKeyBtn");
        const klClearBtn = document.getElementById("klClearBtn");

        if (!klEditor) return;

        klClearBtn?.addEventListener("click", () => {
            this.keyLayoutDefs = [];
            this.selectedIndices = new Set();
            this._commitKeyLayoutDefs();
        });

        this._setupKlAddPopup();

        klAddBtn?.addEventListener("click", () => {
            this._openKlAddPopup?.();
        });

        //grid snapper
        const klGridSlider = document.getElementById("klGridSlider");
        const klGridLabel = document.getElementById("klGridLabel");
        const gridPxValues = [0, 3.125, 6.25, 9.375, 12.5, 15.625, 18.75, 21.875, 25, 31.25, 37.5, 43.75, 50, 75, 100, 150];
        const gridLabels = ["none", "0.06u", "0.13u", "0.19u", "0.25u", "0.31u", "0.38u", "0.44u", "0.5u", "0.63u", "0.75u", "0.88u", "1u", "1.5u", "2u", "3u"];
        klGridSlider?.addEventListener("input", () => {
            const idx = parseInt(klGridSlider.value);
            this._klGridPx = gridPxValues[idx] ?? 0;
            if (klGridLabel) klGridLabel.textContent = gridLabels[idx] ?? "none";
        });

        document.addEventListener("pointermove", (e) => this._onKlPointerMove(e));
        document.addEventListener("pointerup", (e) => this._onKlPointerUp(e));
        const previewScrollArea = document.getElementById("previewScrollArea");
        previewScrollArea?.addEventListener("pointerdown", (e) => {
            if (e.button !== 0) return;
            if (e.target.closest("[data-kl-idx]")) return;
            e.preventDefault();
            previewScrollArea.setPointerCapture(e.pointerId);
            const additive = e.shiftKey || e.ctrlKey || e.metaKey;
            this._klMarquee = {
                startX: e.clientX, startY: e.clientY,
                moved: false,
                additive,
                baseSelection: additive ? new Set(this.selectedIndices) : new Set(),
            };
            this._ensureMarqueeEl();
        });

        previewScrollArea?.addEventListener("contextmenu", (e) => {
            const elTarget = e.target.closest("[data-kl-idx]");
            if (elTarget) {
                const idx = +elTarget.dataset.klIdx;
                if (!this.selectedIndices.has(idx)) this._selectOnly(idx);
            } else if (!this.selectedIndices.size) {
                return;
            }
            e.preventDefault();
            this._showKlContextMenu(e.clientX, e.clientY);
        });

        const klUndoBtn = document.getElementById("klUndoBtn");
        const klRedoBtn = document.getElementById("klRedoBtn");
        klUndoBtn?.addEventListener("click", () => this._klUndo());
        klRedoBtn?.addEventListener("click", () => this._klRedo());
        this._updateUndoRedoButtons();

        document.addEventListener("keydown", (e) => {
            if (!this.keyLayoutMode) return;
            const isTyping = e.target.matches("input[type='text'], input[type='number'], textarea, .color-hex-input, .kl-inline-label-edit, .kl-tree-attr-input");
            if (isTyping) return;

            const ctrlOrCmd = e.ctrlKey || e.metaKey;
            if (ctrlOrCmd && e.key.toLowerCase() === "z") {
                e.preventDefault();
                if (e.shiftKey) this._klRedo(); else this._klUndo();
                return;
            }
            if (ctrlOrCmd && e.key.toLowerCase() === "y") {
                e.preventDefault();
                this._klRedo();
                return;
            }
            if (e.key === "Delete" || e.key === "Backspace") {
                if (!this.selectedIndices.size) return;
                e.preventDefault();
                this._deleteSelectedKlElements();
                return;
            }
            if (e.key === "Escape") {
                this._clearSelection();
            }
        });

        this._syncKeyLayoutEditorUI();
    }

    _openKeyPicker(anchor, { scope, getKeys, setKeys, keepOne = false }) {
        this._closeKeyPicker?.();
        const accepts = KEY_PICKER_SCOPES[scope] ?? KEY_PICKER_SCOPES.binding;

        const picker = document.createElement("div");
        picker.className = "kl-key-picker";

        const refreshSelected = () => {
            const keys = new Set(getKeys());
            picker.querySelectorAll(".kl-add-tile").forEach(btn => {
                btn.classList.toggle("kl-add-tile--selected", keys.has(btn.dataset.type));
            });
        };

        for (const cat of ELEMENT_CATALOG) {
            const groups = cat.groups
                .map(group => ({ label: group.label, tiles: group.tiles.filter(([type]) => accepts(type)) }))
                .filter(group => group.tiles.length);
            if (!groups.length) continue;

            const catLabel = document.createElement("div");
            catLabel.className = "kl-key-picker-cat";
            catLabel.textContent = cat.label;
            picker.appendChild(catLabel);

            for (const group of groups) {
                const groupEl = document.createElement("div");
                groupEl.className = "kl-tile-group";
                const groupLbl = document.createElement("div");
                groupLbl.className = "kl-tile-group-label";
                groupLbl.textContent = group.label;
                groupEl.appendChild(groupLbl);
                for (const [type, name, span] of group.tiles) {
                    const btn = document.createElement("button");
                    btn.type = "button";
                    btn.className = "kl-add-tile";
                    btn.dataset.type = type;
                    btn.textContent = name;
                    btn.title = type;
                    if (span > 1) btn.dataset.span = span;
                    groupEl.appendChild(btn);
                }
                picker.appendChild(groupEl);
            }
        }

        picker.addEventListener("click", (e) => {
            const tile = e.target.closest(".kl-add-tile");
            if (!tile) return;
            const keys = getKeys();
            const idx = keys.indexOf(tile.dataset.type);
            if (idx === -1) keys.push(tile.dataset.type);
            else if (!keepOne || keys.length > 1) keys.splice(idx, 1);
            setKeys(keys);
            refreshSelected();
        });

        document.body.appendChild(picker);
        refreshSelected();

        //below the button, kept inside the window
        const rect = anchor.getBoundingClientRect();
        const pw = picker.offsetWidth, ph = picker.offsetHeight;
        let left = Math.min(rect.right - pw, window.innerWidth - pw - 8);
        let top = rect.bottom + 4;
        if (top + ph > window.innerHeight - 8) top = Math.max(8, rect.top - ph - 4);
        picker.style.left = `${Math.max(8, left)}px`;
        picker.style.top = `${top}px`;

        const onPointerDown = (e) => {
            if (!picker.contains(e.target) && e.target !== anchor) close();
        };
        const onKeyDown = (e) => { if (e.key === "Escape") close(); };
        const close = () => {
            picker.remove();
            document.removeEventListener("pointerdown", onPointerDown, true);
            document.removeEventListener("keydown", onKeyDown, true);
            if (this._closeKeyPicker === close) this._closeKeyPicker = null;
        };
        document.addEventListener("pointerdown", onPointerDown, true);
        document.addEventListener("keydown", onKeyDown, true);
        this._closeKeyPicker = close;
    }

    _makeKeyPickerButton(scope, getKeys, setKeys, keepOne = false) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cfg-btn kl-key-add-btn";
        btn.textContent = "+";
        btn.title = "pick keys";
        btn.draggable = false;
        btn.addEventListener("click", (e) => {
            e.preventDefault();
            e.stopPropagation();
            if (this._closeKeyPicker) { this._closeKeyPicker(); return; }
            this._openKeyPicker(btn, { scope, getKeys, setKeys, keepOne });
        });
        return btn;
    }

    _setupKlAddPopup() {
        const popup = document.getElementById("klAddPopup");
        const tabsEl = document.getElementById("klAddTabs");
        const labelRow = document.getElementById("klAddLabelRow");
        const labelHdr = document.getElementById("klAddLabelHdr");
        const labelsEl = document.getElementById("klAddLabelInputs");
        const wInput = document.getElementById("klAddW");
        const hInput = document.getElementById("klAddH");
        const confirmBtn = document.getElementById("klAddConfirmBtn");
        const keysRow = document.getElementById("klAddKeysRow");
        const keysInput = document.getElementById("klAddKeys");
        const DEFAULT_HISTORY_KEYS = ["key_a", "key_d"];
        
        if (keysInput) {
            document.getElementById("klAddKeysField")?.appendChild(this._makeKeyPickerButton(
                "history",
                () => parseKeyList(keysInput.value),
                (keys) => { keysInput.value = keys.join(" "); },
            ));
        }
        
        if (!popup || !tabsEl) return;

        const LABEL_DEFAULTS = {
            scroller: ["M3", "🡅", "🡇"],
            scroll_updown: ["🡅", "🡇"],
        };

        const SIZE_DEFAULTS = {
            mouse_pad: [5, 3.5],
            gp_joystick_ls: [3, 3],
            gp_joystick_rs: [3, 3],
            input_history: [6, 2],
        };

        const CATS = ELEMENT_CATALOG;

        const NO_MULTIBIND = new Set(["mouse_pad", "gp_joystick_ls", "gp_joystick_rs", "input_history"]);
        let selectedTypes = [];

        CATS.forEach((cat, ci) => {
            const radio = document.createElement("input");
            radio.type = "radio";
            radio.className = "radiotab";
            radio.name = "klAddTab";
            radio.id = `klTab_${cat.id}`;
            if (ci === 0) radio.defaultChecked = true;
            tabsEl.appendChild(radio);

            const lbl = document.createElement("label");
            lbl.className = "label";
            lbl.htmlFor = `klTab_${cat.id}`;
            lbl.textContent = cat.label;
            tabsEl.appendChild(lbl);

            const panel = document.createElement("div");
            panel.className = "panel";

            cat.groups.forEach(group => {
                const groupEl = document.createElement("div");
                groupEl.className = "kl-tile-group";

                const groupLbl = document.createElement("div");
                groupLbl.className = "kl-tile-group-label";
                groupLbl.textContent = group.label;
                groupEl.appendChild(groupLbl);

                group.tiles.forEach(([type, name, span]) => {
                    const btn = document.createElement("button");
                    btn.className = "kl-add-tile" + (selectedTypes.includes(type) ? " kl-add-tile--selected" : "");
                    btn.dataset.type = type;
                    btn.dataset.name = name;
                    btn.textContent = name;
                    btn.title = type;
                    if (span > 1) btn.dataset.span = span;
                    groupEl.appendChild(btn);
                });

                panel.appendChild(groupEl);
            });

            tabsEl.appendChild(panel);
        });

        const primaryType = () => selectedTypes.length ? normalizePipeType(selectedTypes.join("|")).split("|")[0] : null;
        const primaryName = () => tabsEl.querySelector(`.kl-add-tile[data-type="${primaryType()}"]`)?.dataset.name ?? primaryType() ?? "";

        const updateConfirmState = () => {
            if (confirmBtn) confirmBtn.disabled = selectedTypes.length === 0;
        };

        const updateLabels = () => {
            const type = primaryType();
            if (!type) { labelRow.style.display = "none"; labelsEl.innerHTML = ""; return; }
            const arity = this.keyLayoutParser.getLabelArity(type);
            const defs = LABEL_DEFAULTS[type];
            if (arity === 0) {
                labelRow.style.display = "none";
                labelsEl.innerHTML = "";
            } else {
                labelRow.style.display = "flex";
                labelHdr.textContent = arity === 1 ? "label" : "labels";
                labelsEl.innerHTML = "";
                for (let i = 0; i < arity; i++) {
                    const inp = document.createElement("input");
                    inp.className = "cfg-input";
                    inp.type = "text";
                    inp.style.flex = "1";
                    inp.value = defs?.[i] ?? (i === 0 ? primaryName() : "");
                    inp.placeholder = i === 0 ? "label" : `label ${i + 1}`;
                    labelsEl.appendChild(inp);
                }
            }
        };

        const updateKeys = () => {
            if (!keysRow) return;
            const isHistory = primaryType() === "input_history";
            keysRow.style.display = isHistory ? "flex" : "none";
            if (isHistory && keysInput) keysInput.value = DEFAULT_HISTORY_KEYS.join(" ");
        };

        const updateSize = () => {
            const sd = SIZE_DEFAULTS[primaryType()];
            wInput.value = sd ? sd[0] : 1;
            hInput.value = sd ? sd[1] : 1;
        };

        const updateDisabledTiles = () => {
            const primary = primaryType();
            const primaryIsCanvas = primary ? NO_MULTIBIND.has(primary) : false;
            tabsEl.querySelectorAll(".kl-add-tile").forEach(btn => {
                const type = btn.dataset.type;
                if (selectedTypes.includes(type)) { btn.disabled = false; return; }
                btn.disabled = primaryIsCanvas || (primary !== null && NO_MULTIBIND.has(type));
            });
        };

        const toggleTile = (type, btn) => {
            const idx = selectedTypes.indexOf(type);
            const prevPrimary = primaryType();
            if (idx === -1) {
                selectedTypes.push(type);
                btn?.classList.add("kl-add-tile--selected");
            } else {
                selectedTypes.splice(idx, 1);
                btn?.classList.remove("kl-add-tile--selected");
            }
            updateDisabledTiles();
            updateConfirmState();
            const primary = primaryType();
            if (primary !== prevPrimary) { updateLabels(); updateSize(); updateKeys(); }
        };

        updateLabels();
        updateSize();
        updateKeys();
        updateDisabledTiles();
        updateConfirmState();

        tabsEl.addEventListener("click", e => {
            const tile = e.target.closest(".kl-add-tile");
            if (!tile) return;
            toggleTile(tile.dataset.type, tile);
        });

        const close = () => { popup.style.display = "none"; this._closeKeyPicker?.(); };

        confirmBtn?.addEventListener("click", () => {
            const type = primaryType();
            const arity = this.keyLayoutParser.getLabelArity(type);
            const w = Math.max(0.25, parseFloat(wInput.value) || 1);
            const h = Math.max(0.25, parseFloat(hInput.value) || 1);
            const compositeType = normalizePipeType(selectedTypes.join("|"));
            const def = { type: compositeType, w, h, x: LAYOUT_ORIGIN.x, y: LAYOUT_ORIGIN.y };

            if (arity === 1) {
                const inp = labelsEl.querySelector("input");
                def.label = inp?.value || primaryName();
            } else if (arity > 1) {
                const inps = labelsEl.querySelectorAll("input");
                const defs = LABEL_DEFAULTS[type] || [];
                def.labels = Array.from(inps).map((inp, i) => inp.value || defs[i] || "");
            } else if (type === "input_history") {
                def.trackedKeys = keysInput ? parseKeyList(keysInput.value) : [...DEFAULT_HISTORY_KEYS];
                def.vertical = false;
                def.scrollSpeed = 200;
                def.highlightOverlap = false;
                def.reverseDirection = false;
            }

            if (this.keyLayoutDefs.length) {
                const last = this.keyLayoutDefs[this.keyLayoutDefs.length - 1];
                def.x = last.x + last.w * 50 + 4;
                def.y = last.y;
            }

            this.keyLayoutDefs.push(def);
            close();
            this._commitKeyLayoutDefs();
        });

        document.getElementById("klAddCancelBtn")?.addEventListener("click", close);
        document.getElementById("klAddCancelBtn2")?.addEventListener("click", close);
        popup.addEventListener("click", e => { if (e.target === popup) close(); });

        this._openKlAddPopup = () => {
            popup.style.display = "flex";
            tabsEl.querySelectorAll(".panel").forEach(p => { p.scrollTop = 0; });
            selectedTypes = [];
            tabsEl.querySelectorAll(".kl-add-tile--selected").forEach(t => t.classList.remove("kl-add-tile--selected"));
            tabsEl.querySelectorAll(".kl-add-tile").forEach(t => { t.disabled = false; });
            updateLabels();
            updateSize();
            updateKeys();
            updateConfirmState();
        };
    }

    _setupPreviewZoomAndGrid() {
        const zoomSlider = document.getElementById("previewZoomSlider");
        const zoomLabel = document.getElementById("previewZoomLabel");
        const previewContent = document.getElementById("klPreviewContent");
        const wrapper = document.getElementById("preview-wrapper");
        const canvas = document.getElementById("klGridCanvas");
        const scrollArea = document.getElementById("previewScrollArea");

        if (zoomSlider && previewContent) {
            const applyZoom = () => {
                const zoom = parseInt(zoomSlider.value);
                if (zoomLabel) zoomLabel.textContent = `${zoom}%`;
                previewContent.style.zoom = `${zoom}%`;
            };
            zoomSlider.addEventListener("input", applyZoom);
            applyZoom();
            this._previewZoomSlider = zoomSlider;
        }

        if (!canvas || !wrapper || !previewContent) return;

        const drawGrid = () => {
            if (!this.keyLayoutMode || !this._klGridPx) { canvas.style.display = "none"; return; }
            const wrapperRect = wrapper.getBoundingClientRect();
            const contentRect = previewContent.getBoundingClientRect();
            canvas.width = wrapperRect.width;
            canvas.height = wrapperRect.height;
            canvas.style.display = "block";
            const ctx = canvas.getContext("2d");
            ctx.clearRect(0, 0, canvas.width, canvas.height);
            const zoom = parseInt(zoomSlider?.value || "75") / 100;
            const gridScreenPx = this._klGridPx * zoom;
            if (gridScreenPx < 2) { canvas.style.display = "none"; return; }
            const originX = contentRect.left - wrapperRect.left;
            const originY = contentRect.top - wrapperRect.top;
            ctx.strokeStyle = "rgba(255,255,255,0.12)";
            ctx.lineWidth = 0.5;
            ctx.beginPath();
            let sx = originX % gridScreenPx;
            while (sx < 0) sx += gridScreenPx;
            for (let x = sx; x <= canvas.width; x += gridScreenPx) { ctx.moveTo(x, 0); ctx.lineTo(x, canvas.height); }
            let sy = originY % gridScreenPx;
            while (sy < 0) sy += gridScreenPx;
            for (let y = sy; y <= canvas.height; y += gridScreenPx) { ctx.moveTo(0, y); ctx.lineTo(canvas.width, y); }
            ctx.stroke();
            if (originX >= 0 && originX <= canvas.width) {
                ctx.strokeStyle = "rgba(255,255,255,0.3)";
                ctx.beginPath(); ctx.moveTo(originX, 0); ctx.lineTo(originX, canvas.height); ctx.stroke();
            }
            if (originY >= 0 && originY <= canvas.height) {
                ctx.strokeStyle = "rgba(255,255,255,0.3)";
                ctx.beginPath(); ctx.moveTo(0, originY); ctx.lineTo(canvas.width, originY); ctx.stroke();
            }
        };

        wrapper.addEventListener("mouseenter", () => { if (this.keyLayoutMode && this._klGridPx > 0) drawGrid(); });
        wrapper.addEventListener("mouseleave", () => { canvas.style.display = "none"; });
        wrapper.addEventListener("mousemove", () => {
            if (this.keyLayoutMode && this._klGridPx > 0) drawGrid();
            else canvas.style.display = "none";
        });
        scrollArea?.addEventListener("scroll", () => { if (canvas.style.display !== "none") drawGrid(); });
    }

    //lazy for now..
    _convertRowsToKeyLayout(settings) {
        return convertLegacyRows(settings, this.layoutParser);
    }

    _buildDefaultKeyLayoutDefs() {
        if (!this.keyLayoutParser) return [];
        const tuples = [
            ["key_1", "1", 1, 1, 56.25, 0],
            ["key_2", "2", 1, 1, 112.5, 0],
            ["key_3", "3", 1, 1, 168.75, 0],
            ["key_4", "4", 1, 1, 225, 0],
            ["key_tab", "TAB", 1.5, 1, 0, 56.25],
            ["key_q", "Q", 1, 1, 81.25, 56.25],
            ["key_w", "W", 1, 1, 137.5, 56.25],
            ["key_e", "E", 1, 1, 193.75, 56.25],
            ["key_r", "R", 1, 1, 250, 56.25],
            ["key_leftshift", "SHIFT", 2, 1, 0, 112.5],
            ["key_a", "A", 1, 1, 106.25, 112.5],
            ["key_s", "S", 1, 1, 162.5, 112.5],
            ["key_d", "D", 1, 1, 218.75, 112.5],
            ["key_f", "F", 1, 1, 275, 112.5],
            ["key_leftctrl", "CTRL", 1.5, 1, 0, 168.75],
            ["key_leftalt", "ALT", 1.5, 1, 81.25, 168.75],
            ["key_space", "SPACE", 3.25, 1, 162.5, 168.75],
            ["mouse_pad", 5, 3.63, 331.25, 37.5],
            ["mouse_left", "M1", 1.625, 0.63, 331.25, 0],
            ["mouse_right", "M2", 1.625, 0.63, 500, 0],
            ["scroller", "-", "🡅", "🡇", 1.5, 0.63, 418.75, 0],
            ["input_history", "key_a,key_d;1;100;1;1", 1, 3.25, -56.25, 56.25],
        ];
        return this.keyLayoutParser.parseAll(tuples);
    }

    _syncKeyLayoutEditorUI() {
        const klEditor = document.getElementById("klEditor");
        const klPreviewControls = document.getElementById("klPreviewControls");
        if (!klEditor) return;
        klEditor.style.display = "flex";
        if (klPreviewControls) klPreviewControls.style.display = this.keyLayoutMode ? "flex" : "none";
    }

    _commitKeyLayoutDefs() {
        this._klUndoStack.push(this._klLastSnapshot);
        if (this._klUndoStack.length > 50) this._klUndoStack.shift();
        this._klRedoStack = [];
        this._klLastSnapshot = structuredClone(this.keyLayoutDefs);
        this._updateUndoRedoButtons();
        this.updateState();
    }

    _resetKlEditorState() {
        this.selectedIndices = new Set();
        this._klUndoStack = [];
        this._klRedoStack = [];
        this._klLastSnapshot = structuredClone(this.keyLayoutDefs);
        this._updateUndoRedoButtons();
    }

    _klUndo() {
        if (!this._klUndoStack.length) return;
        const prev = this._klUndoStack.pop();
        this._klRedoStack.push(structuredClone(this.keyLayoutDefs));
        if (this._klRedoStack.length > 50) this._klRedoStack.shift();
        this.keyLayoutDefs = prev;
        this._klLastSnapshot = structuredClone(prev);
        this.selectedIndices = new Set();
        this._updateUndoRedoButtons();
        this.updateState();
    }

    _klRedo() {
        if (!this._klRedoStack.length) return;
        const next = this._klRedoStack.pop();
        this._klUndoStack.push(structuredClone(this.keyLayoutDefs));
        if (this._klUndoStack.length > 50) this._klUndoStack.shift();
        this.keyLayoutDefs = next;
        this._klLastSnapshot = structuredClone(next);
        this.selectedIndices = new Set();
        this._updateUndoRedoButtons();
        this.updateState();
    }

    _updateUndoRedoButtons() {
        const undoBtn = document.getElementById("klUndoBtn");
        const redoBtn = document.getElementById("klRedoBtn");
        if (undoBtn) undoBtn.disabled = !this._klUndoStack.length;
        if (redoBtn) redoBtn.disabled = !this._klRedoStack.length;
    }

    _deleteSelectedKlElements() {
        if (!this.selectedIndices.size) return;
        const toDelete = [...this.selectedIndices].sort((a, b) => b - a);
        for (const idx of toDelete) this.keyLayoutDefs.splice(idx, 1);
        this.selectedIndices = new Set();
        this._commitKeyLayoutDefs();
    }

    _hideKlContextMenu() {
        if (this._klContextMenuCloseHandler) {
            document.removeEventListener("pointerdown", this._klContextMenuCloseHandler);
            document.removeEventListener("keydown", this._klContextMenuKeyHandler);
            this._klContextMenuCloseHandler = null;
            this._klContextMenuKeyHandler = null;
        }
        this._klContextMenuEl?.remove();
        this._klContextMenuEl = null;
    }

    _showKlContextMenu(clientX, clientY) {
        this._hideKlContextMenu();

        const menu = document.createElement("div");
        menu.className = "kl-context-menu";

        const count = this.selectedIndices.size;
        const delItem = document.createElement("button");
        delItem.className = "kl-context-menu-item";
        delItem.textContent = count > 1 ? `delete ${count} elements` : "delete element";
        
        delItem.addEventListener("click", () => {
            this._deleteSelectedKlElements();
            this._hideKlContextMenu();
        });
        
        menu.appendChild(delItem);

        document.body.appendChild(menu);
        this._klContextMenuEl = menu;

        const rect = menu.getBoundingClientRect();
        const left = Math.min(clientX, window.innerWidth - rect.width - 4);
        const top = Math.min(clientY, window.innerHeight - rect.height - 4);
        menu.style.left = `${Math.max(4, left)}px`;
        menu.style.top = `${Math.max(4, top)}px`;

        this._klContextMenuCloseHandler = (e) => {
            if (!menu.contains(e.target)) this._hideKlContextMenu();
        };
        
        this._klContextMenuKeyHandler = (e) => {
            if (e.key === "Escape") this._hideKlContextMenu();
        };

        setTimeout(() => {
            document.addEventListener("pointerdown", this._klContextMenuCloseHandler);
            document.addEventListener("keydown", this._klContextMenuKeyHandler);
        }, 0);
    }

    _selectOnly(idx) {
        this.selectedIndices = new Set([idx]);
        this._applySelectionClasses();
    }

    _clearSelection() {
        if (!this.selectedIndices.size) return;
        this.selectedIndices = new Set();
        this._applySelectionClasses();
    }

    _applySelectionClasses() {
        const canvas = document.getElementById("preview-keyboard");
        const sidebarList = document.getElementById("klElementList");
        
        canvas?.querySelectorAll("[data-kl-idx]").forEach(el => {
            el.classList.toggle("kl-selected", this.selectedIndices.has(+el.dataset.klIdx));
        });
        
        sidebarList?.querySelectorAll(".kl-tree-node[data-kl-idx]").forEach(el => {
            el.classList.toggle("kl-selected", this.selectedIndices.has(+el.dataset.klIdx));
        });
    }

    _ensureMarqueeEl() {
        if (this._klMarqueeEl) return;
        const el = document.createElement("div");
        el.className = "kl-marquee";
        document.body.appendChild(el);
        this._klMarqueeEl = el;
    }

    _updateKlMarquee(e) {
        const m = this._klMarquee;
        if (!m) return;

        if (!m.moved && (Math.abs(e.clientX - m.startX) > 3 || Math.abs(e.clientY - m.startY) > 3)) {
            m.moved = true;
        }

        const left = Math.min(m.startX, e.clientX);
        const top = Math.min(m.startY, e.clientY);
        const width = Math.abs(e.clientX - m.startX);
        const height = Math.abs(e.clientY - m.startY);
        if (this._klMarqueeEl) {
            Object.assign(this._klMarqueeEl.style, {
                left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px`,
                display: m.moved ? "block" : "none",
            });
        }

        if (!m.moved) return;
        const box = { left, top, right: left + width, bottom: top + height };
        const next = new Set(m.baseSelection);
        document.querySelectorAll('#preview-keyboard [data-kl-idx]').forEach(el => {
            const r = el.getBoundingClientRect();
            const intersects = r.left < box.right && r.right > box.left && r.top < box.bottom && r.bottom > box.top;
            if (intersects) next.add(+el.dataset.klIdx);
        });
        this.selectedIndices = next;
        this._applySelectionClasses();
    }

    _finishKlMarquee() {
        const m = this._klMarquee;
        if (!m) return;
        this._klMarquee = null;
        this._klMarqueeEl?.remove();
        this._klMarqueeEl = null;
        if (!m.moved && !m.additive) this._clearSelection();
    }

    _removeIndexAndShiftSelection(removedIdx) {
        const next = new Set();
        for (const idx of this.selectedIndices) {
            if (idx === removedIdx) continue;
            next.add(idx > removedIdx ? idx - 1 : idx);
        }
        this.selectedIndices = next;
    }

    _renderKeyLayoutList() {
        const list = document.getElementById("klElementList");
        if (!list) return;

        //save open state before clearing
        const openItems = new Set();
        const openSubgroups = new Set(); //`${idx}:${subgroupLabel}`
        list.querySelectorAll('.kl-tree-node[data-kl-idx]').forEach(node => {
            const idx = node.dataset.klIdx;
            const det = node.querySelector(':scope > details');
            if (det?.open) openItems.add(idx);
            node.querySelectorAll('.kl-tree-subgroup').forEach(sub => {
                if (sub.open) openSubgroups.add(`${idx}:${sub.querySelector('summary')?.textContent}`);
            });
        });

        list.innerHTML = "";
        if (!this.keyLayoutDefs.length) {
            list.innerHTML = '<div class="kl-tree-empty">no elements</div>';
            return;
        }

        const getShortName = (def) => {
            if (def.type === "$") return "spacer";
            const pipeKeys = def.type.includes("|") ? def.type.split("|") : null;
            if (def.label) return pipeKeys?.length > 1 ? `${def.label} [+${pipeKeys.length - 1}]` : def.label;
            if (def.labels?.length) return def.labels.filter(Boolean).join("/");
            if (pipeKeys?.length > 1) {
                const primary = pipeKeys[pipeKeys.length - 1].replace(/^key_/, "").replace(/_/g, " ").toUpperCase();
                return `${primary} [+${pipeKeys.length - 1}]`;
            }
            return def.type.replace(/^key_/, "").replace(/^mouse_/, "").replace(/^gp_/, "").replace(/_/g, " ").toUpperCase();
        };

        const numFmt = (n) => Number(n).toFixed(2).replace(/\.?0+$/, "");
        let dragSrcIdx = -1;

        const clearDropIndicators = () => {
            root.querySelectorAll(".kl-drop-before, .kl-drop-after").forEach(n => {
                n.classList.remove("kl-drop-before", "kl-drop-after");
            });
        };

        const canvas = document.getElementById("preview-keyboard");
        const makeNode = (def, idx) => {
            const node = document.createElement("li");
            node.className = "kl-tree-node";
            node.dataset.klIdx = String(idx);
            if (def.type !== "$") {
                node.addEventListener("mouseenter", () => {
                    const cEl = canvas?.querySelector(`[data-kl-idx="${idx}"]`);
                    if (cEl) { cEl.classList.add("kl-hover-highlight"); cEl.scrollIntoView({ block: "nearest", inline: "nearest" }); }
                });
                node.addEventListener("mouseleave", () => {
                    canvas?.querySelector(`[data-kl-idx="${idx}"]`)?.classList.remove("kl-hover-highlight");
                });
            }

            const itemDetails = document.createElement("details");
            const summary = document.createElement("summary");
            const handle = document.createElement("span");
            handle.className = "kl-drag-handle";
            handle.textContent = "⠿";
            handle.title = "drag to reorder";

            const nameEl = document.createElement("span");
            nameEl.className = "kl-tree-name";
            nameEl.textContent = getShortName(def);

            const posEl = document.createElement("span");
            posEl.className = "kl-tree-pos";
            posEl.textContent = `${numFmt(def.x - LAYOUT_ORIGIN.x)},${numFmt(def.y - LAYOUT_ORIGIN.y)}`;

            const delBtn = document.createElement("button");
            delBtn.className = "kl-tree-del";
            delBtn.textContent = "x";
            delBtn.title = "delete";
            delBtn.addEventListener("click", (e) => {
                e.stopPropagation();
                e.preventDefault();
                this.keyLayoutDefs.splice(idx, 1);
                this._removeIndexAndShiftSelection(idx);
                this._commitKeyLayoutDefs();
            });

            const styleBaseType = def.type.split("|")[0];
            const styleSupported = ("label" in def)
                || (("labels" in def) && styleBaseType !== "mouse_side")
                || def.type === "input_history";

            summary.append(handle, delBtn, posEl, nameEl);
            itemDetails.appendChild(summary);

            const attrList = document.createElement("ul");
            attrList.draggable = false;

            const makeSettingRow = (labelText, valueEl, extraClass = "") => {
                const li = document.createElement("li");
                li.className = "kl-tree-attr" + (extraClass ? ` ${extraClass}` : "");
                const lbl = document.createElement("span");
                lbl.className = "kl-tree-attr-label";
                lbl.textContent = labelText;
                const valueList = document.createElement("ul");
                valueList.className = "kl-tree-attr-value";
                valueList.draggable = false;
                const valueItem = document.createElement("li");
                
                valueItem.appendChild(valueEl);
                valueList.appendChild(valueItem);
                li.append(lbl, valueList);
                
                return li;
            };

            //picker { scope, get, set, keepOne }
            const makeAttrRow = (labelText, getValue, setValue, type = "text", picker = null) => {
                const inp = document.createElement("input");
                inp.type = type;
                const commitChange = (value) => {
                    setValue(value);
                    posEl.textContent = `${numFmt(def.x - LAYOUT_ORIGIN.x)},${numFmt(def.y - LAYOUT_ORIGIN.y)}`;
                    nameEl.textContent = getShortName(def);
                    this._commitKeyLayoutDefs();
                };

                if (type === "checkbox") {
                    inp.checked = !!getValue();
                    inp.addEventListener("change", () => commitChange(inp.checked));
                    const li = document.createElement("li");
                    li.className = "kl-tree-attr kl-tree-attr--check";
                    const label = document.createElement("label");
                    label.className = "cfg-checkbox";
                    const box = document.createElement("span");
                    box.className = "cfg-checkbox-box";
                    const text = document.createElement("span");
                    text.className = "cfg-checkbox-label";
                    text.textContent = labelText;
                    label.append(inp, box, text);
                    li.appendChild(label);
                    return li;
                }

                inp.className = "kl-tree-attr-input";
                inp.value = getValue();
                if (type === "number") { inp.step = "0.25"; }
                inp.addEventListener("change", () => commitChange(inp.value));
                if (!picker) return makeSettingRow(labelText, inp);

                const wrap = document.createElement("div");
                wrap.className = "kl-key-field";
                const btn = this._makeKeyPickerButton(picker.scope, picker.get, (keys) => {
                    picker.set(keys);
                    inp.value = getValue();
                    nameEl.textContent = getShortName(def);
                    this._commitKeyLayoutDefs();
                }, picker.keepOne);
                
                wrap.append(inp, btn);
                
                return makeSettingRow(labelText, wrap);
            };

            const makeColorOverrideRow = (labelText, styleKey) => {
                const wrap = document.createElement("div");
                wrap.className = "kl-tree-color-wrap";

                const swatch = document.createElement("input");
                swatch.type = "color";
                swatch.className = "kl-tree-color-swatch";

                const hexInput = document.createElement("input");
                hexInput.type = "text";
                hexInput.className = "kl-tree-attr-input kl-tree-color-hex";
                hexInput.maxLength = 9;

                const globalDefault = () => document.getElementById(`${styleKey}hex`)?.value || "#000000";
                hexInput.placeholder = globalDefault();

                const hex6 = (v) => /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/.test(v) ? v.slice(0, 7) : "#000000";
                const refresh = () => {
                    const v = def.style?.[styleKey] ?? "";
                    hexInput.value = v;
                    swatch.value = hex6(v || globalDefault());
                };
                refresh();

                const commit = (v) => {
                    if (!v) {
                        if (def.style) delete def.style[styleKey];
                    } else {
                        def.style = def.style || {};
                        def.style[styleKey] = v;
                    }
                    this._commitKeyLayoutDefs();
                };

                swatch.addEventListener("input", () => { hexInput.value = swatch.value; });
                swatch.addEventListener("change", () => commit(swatch.value));
                hexInput.addEventListener("change", () => {
                    const v = hexInput.value.trim();
                    hexInput.value = v;
                    swatch.value = hex6(v || globalDefault());
                    commit(v);
                });

                wrap.append(swatch, hexInput);
                return makeSettingRow(labelText, wrap, "kl-tree-attr--color");
            };

            // unset stuff falls back to default
            const styleAccess = (styleKey) => ({
                get: () => def.style?.[styleKey],

                set: (value) => {
                    def.style = def.style || {};
                    def.style[styleKey] = value;
                },

                clear: () => {
                    if (!def.style) return;

                    delete def.style[styleKey];

                    if (!Object.keys(def.style).length) delete def.style;
                },

                globalValue: () => document.getElementById(styleKey)?.value,
            });

            const fieldAccess = (field, globalValue) => ({
                get: () => def[field],
                set: (value) => { def[field] = value; },
                clear: () => { delete def[field]; },
                globalValue,
            });

            const makeOverrideReset = () => {
                const reset = document.createElement("button");

                reset.type = "button";
                reset.className = "kl-tree-override-reset";
                reset.textContent = "×";
                reset.title = "reset to the global value";

                return reset;
            };

            const makeCheckboxOverrideRow = (labelText, access) => {
                const inp = document.createElement("input");
                const reset = makeOverrideReset();

                inp.type = "checkbox";

                const refresh = () => {
                    const overridden = access.get() != null;

                    inp.checked = overridden ? !!access.get() : !!access.globalValue();
                    reset.style.visibility = overridden ? "visible" : "hidden";
                };

                refresh();

                inp.addEventListener("change", () => {
                    access.set(inp.checked);
                    refresh();
                    this._commitKeyLayoutDefs();
                });

                reset.addEventListener("click", () => {
                    access.clear();
                    refresh();
                    this._commitKeyLayoutDefs();
                });

                const li = document.createElement("li");
                const label = document.createElement("label");
                const box = document.createElement("span");
                const text = document.createElement("span");

                li.className = "kl-tree-attr kl-tree-attr--check kl-tree-attr--check-override";
                label.className = "cfg-checkbox";
                box.className = "cfg-checkbox-box";
                text.className = "cfg-checkbox-label";
                text.textContent = labelText;
                label.append(inp, box, text);
                li.append(label, reset);

                return li;
            };

            const makeSliderOverrideRow = (labelText, access, { min, max, step, format = (v) => `${v}px` }) => {
                const wrap = document.createElement("div");
                wrap.className = "kl-tree-slider-wrap";

                const range = document.createElement("input");
                range.type = "range";
                range.min = String(min);
                range.max = String(max);
                range.step = String(step);
                range.className = "cfg-range kl-tree-attr-range";
                range.draggable = false;

                const val = document.createElement("span");
                val.className = "kl-tree-attr-rangeval";

                const reset = makeOverrideReset();

                const refresh = () => {
                    const overridden = access.get() != null;
                    const v = overridden ? access.get() : (access.globalValue() ?? String(min));

                    range.value = String(v);
                    val.textContent = format(parseFloat(v));
                    reset.style.visibility = overridden ? "visible" : "hidden";
                };
                
                refresh();

                range.addEventListener("input", () => {
                    val.textContent = format(parseFloat(range.value));
                });
                
                range.addEventListener("change", () => {
                    access.set(parseFloat(range.value));
                    refresh();
                    this._commitKeyLayoutDefs();
                });

                reset.addEventListener("click", () => {
                    access.clear();
                    refresh();
                    this._commitKeyLayoutDefs();
                });

                wrap.append(range, val, reset);
                
                return makeSettingRow(labelText, wrap, "kl-tree-attr--slider");
            };

            attrList.appendChild(makeAttrRow("x", () => numFmt(def.x - LAYOUT_ORIGIN.x), (v) => { def.x = parseFloat(v) + LAYOUT_ORIGIN.x; }, "number"));
            attrList.appendChild(makeAttrRow("y", () => numFmt(def.y - LAYOUT_ORIGIN.y), (v) => { def.y = parseFloat(v) + LAYOUT_ORIGIN.y; }, "number"));
            attrList.appendChild(makeAttrRow("w", () => numFmt(def.w), (v) => { def.w = Math.max(0.25, parseFloat(v) || 1); }, "number"));
            attrList.appendChild(makeAttrRow("h", () => numFmt(def.h), (v) => { def.h = Math.max(0.25, parseFloat(v) || 1); }, "number"));
            if ("label" in def) {
                const keyScope = SCROLL_TYPES.has(def.type.split("|")[0]) ? "alias" : "binding";
                
                attrList.appendChild(makeAttrRow("key", () => def.type, (v) => { def.type = normalizePipeType(v.trim() || "key_a"); }, "text", {
                    scope: keyScope,
                    keepOne: true,
                    get: () => def.type.split("|"),
                    set: (keys) => { def.type = normalizePipeType(keys.join("|") || "key_a"); },
                }));
                
                attrList.appendChild(makeAttrRow("label", () => def.label || "", (v) => { def.label = v; }));
                attrList.appendChild(makeAttrRow("move to top when active", () => def.moveToTop, (v) => { def.moveToTop = v; }, "checkbox"));
            }
            if ("labels" in def) {
                const baseType = def.type.split("|")[0];
                def.labels.forEach((_lv, li) => {
                    const names = { scroller: ["M3", "up", "down"], scroll_updown: ["up", "down"], mouse_side: ["M5", "M4"] };
                    const labelName = names[baseType]?.[li] ?? `label ${li}`;
                    attrList.appendChild(makeAttrRow(labelName, () => def.labels[li] || "", (v) => { def.labels[li] = v; }));
                });
                if (baseType === "scroller" || baseType === "scroll_updown") {
                    const setExtras = (extras) => { def.type = extras.length ? [baseType, ...extras].join("|") : baseType; };
                    
                    attrList.appendChild(makeAttrRow("also keys", () => def.type.split("|").slice(1).join("|"), (v) => setExtras(parseKeyList(v)), "text", {
                        scope: "alias",
                        get: () => def.type.split("|").slice(1),
                        set: setExtras,
                    }));
                }
                attrList.appendChild(makeAttrRow("move to top when active", () => def.moveToTop, (v) => { def.moveToTop = v; }, "checkbox"));
            }
            if (def.type === "input_history") {
                attrList.appendChild(makeAttrRow("keys", () => (def.trackedKeys ?? []).join(" "), (v) => {
                    def.trackedKeys = parseKeyList(v);
                },
                "text",
                {
                    scope: "history",
                    get: () => [...(def.trackedKeys ?? [])],
                    set: (keys) => { def.trackedKeys = keys; },
                }));
                
                attrList.appendChild(makeAttrRow("vertical", () => def.vertical, (v) => { def.vertical = v; }, "checkbox"));
                attrList.appendChild(makeAttrRow("reverse direction", () => def.reverseDirection, (v) => { def.reverseDirection = v; }, "checkbox"));
                attrList.appendChild(makeAttrRow("highlight overlap", () => def.highlightOverlap, (v) => { def.highlightOverlap = v; }, "checkbox"));
                attrList.appendChild(makeAttrRow("scroll speed", () => def.scrollSpeed ?? 200, (v) => { def.scrollSpeed = Math.max(1, parseFloat(v) || 200); }, "number"));
                attrList.appendChild(makeAttrRow("perfect gap (ms)", () => def.perfectGapMs ?? 0, (v) => { def.perfectGapMs = Math.max(0, parseFloat(v) || 0); }, "number"));
            }

            if (JOYSTICK_TYPES.has(def.type)) {
                const globalChecked = (id) => () => document.getElementById(id)?.checked ?? false;

                attrList.appendChild(makeCheckboxOverrideRow("invert x axis", fieldAccess("invertX", globalChecked("gamepad_invert_x"))));
                attrList.appendChild(makeCheckboxOverrideRow("invert y axis", fieldAccess("invertY", globalChecked("gamepad_invert_y"))));

                attrList.appendChild(makeSliderOverrideRow(
                    "deadzone",
                    fieldAccess("deadzone", () => document.getElementById("gamepad_deadzone")?.value),
                    { min: 0, max: 50, step: 1, format: (value) => `${value}%` },
                ));
            }

            const groupsList = document.createElement("ul");
            
            groupsList.className = "kl-tree-groups";
            groupsList.draggable = false;
            
            const groupItem = (groupDetails) => {
                const li = document.createElement("li");
                li.appendChild(groupDetails);
                return li;
            };

            const optionsDetails = document.createElement("details");
            optionsDetails.className = "kl-tree-subgroup";
            optionsDetails.open = true;
            const optionsSummary = document.createElement("summary");
            optionsSummary.textContent = "options";
            optionsDetails.append(optionsSummary, attrList);
            groupsList.appendChild(groupItem(optionsDetails));

            if (styleSupported) {
                const KEY_STYLE_LABELS = {
                    key_inactive_bg_color: "bg color", key_active_bg_color: "active bg color",
                    key_outline_color: "outline color", key_glow_color: "glow / active color",
                    key_active_font_color: "active font color", key_inactive_font_color: "inactive font color",
                    key_border_radius_idle: "border radius", key_border_radius_pressed: "pressed radius",
                    key_glow_radius: "glow radius", key_outline_width_idle: "outline width",
                    key_outline_width_pressed: "pressed outline width", key_press_scale: "press scale",
                };
                const HISTORY_STYLE_LABELS = {
                    key_inactive_bg_color: "lane background", key_active_bg_color: "press bar color",
                    key_outline_color: "lane border", key_glow_color: "perfect gap color",
                    key_active_font_color: "overlap highlight", key_border_radius_idle: "lane corner radius",
                };
                const isHistory = def.type === "input_history";
                const STYLE_LABELS = isHistory ? HISTORY_STYLE_LABELS : KEY_STYLE_LABELS;

                const SLIDER_RANGES = {
                    key_border_radius_idle: { min: 0, max: 40, step: 1 },
                    key_border_radius_pressed: { min: 0, max: 40, step: 1 },
                    key_glow_radius: { min: 0, max: 80, step: 2 },
                    key_outline_width_idle: { min: 0, max: 10, step: 0.25 },
                    key_outline_width_pressed: { min: 0, max: 10, step: 0.25 },
                    key_press_scale: { min: 0, max: 300, step: 5, format: (v) => `${(v / 100).toFixed(2)}x` },
                };

                const overridesList = document.createElement("ul");
                overridesList.draggable = false; //same slider-drag-hijack concern as attrList above
                for (const styleKey of STYLE_OVERRIDE_KEYS) {
                    if (!(styleKey in STYLE_LABELS)) continue; //e.g. input_history has no "pressed" state or label text
                    if (styleKey in SLIDER_RANGES) {
                        overridesList.appendChild(makeSliderOverrideRow(STYLE_LABELS[styleKey], styleAccess(styleKey), SLIDER_RANGES[styleKey]));
                    } else {
                        overridesList.appendChild(makeColorOverrideRow(STYLE_LABELS[styleKey], styleKey));
                    }
                }

                const overridesDetails = document.createElement("details");
                overridesDetails.className = "kl-tree-subgroup";
                const overridesSummary = document.createElement("summary");
                overridesSummary.textContent = "style overrides";
                overridesDetails.append(overridesSummary, overridesList);
                groupsList.appendChild(groupItem(overridesDetails));
            }

            itemDetails.appendChild(groupsList);
            node.appendChild(itemDetails);
            node.draggable = false;
            
            handle.addEventListener("pointerdown", () => {
                node.draggable = true;
                document.addEventListener("pointerup", () => { node.draggable = false; }, { once: true });
            });
            node.addEventListener("dragstart", (e) => {
                if (e.target !== node) return;
                dragSrcIdx = idx;
                e.dataTransfer.effectAllowed = "move";
                e.dataTransfer.setData("text/plain", String(idx));
                const ghost = node.cloneNode(true);
                ghost.style.cssText += ";position:fixed;top:-9999px;left:-9999px;width:" + node.offsetWidth + "px;pointer-events:none;";
                document.body.appendChild(ghost);
                const rect = node.getBoundingClientRect();
                e.dataTransfer.setDragImage(ghost, e.clientX - rect.left, e.clientY - rect.top);
                requestAnimationFrame(() => { node.classList.add("kl-dragging"); ghost.remove(); });
            });

            node.addEventListener("dragend", () => {
                node.draggable = false;
                node.classList.remove("kl-dragging");
                clearDropIndicators();
                dragSrcIdx = -1;
            });

            node.addEventListener("dragover", (e) => {
                if (dragSrcIdx < 0 || dragSrcIdx === idx) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "move";
                clearDropIndicators();
                const rect = node.getBoundingClientRect();
                node.classList.add(e.clientY < rect.top + rect.height / 2 ? "kl-drop-before" : "kl-drop-after");
            });

            node.addEventListener("drop", (e) => {
                e.preventDefault();
                if (dragSrcIdx < 0 || dragSrcIdx === idx) return;
                const rect = node.getBoundingClientRect();
                const above = e.clientY < rect.top + rect.height / 2;
                const tgtIdx = idx;

                const [item] = this.keyLayoutDefs.splice(dragSrcIdx, 1);
                const adjTgt = dragSrcIdx < tgtIdx ? tgtIdx - 1 : tgtIdx;
                this.keyLayoutDefs.splice(above ? adjTgt + 1 : adjTgt, 0, item);
                this._clearSelection();
                this._commitKeyLayoutDefs();
            });

            return node;
        };

        const root = document.createElement("ul");
        root.className = "tree-view";

        const rootItem = document.createElement("li");
        rootItem.className = "kl-tree-root";
        const rootLabel = document.createElement("span");
        rootLabel.className = "kl-tree-root-label";
        rootLabel.textContent = "elements";
        const rootCount = document.createElement("span");
        rootCount.className = "kl-tree-count";
        rootCount.textContent = String(this.keyLayoutDefs.length);
        const branch = document.createElement("ul");
        branch.className = "kl-tree-branch";
        
        for (let i = this.keyLayoutDefs.length - 1; i >= 0; i--) {
            branch.appendChild(makeNode(this.keyLayoutDefs[i], i));
        }
        
        rootItem.append(rootLabel, rootCount, branch);
        root.appendChild(rootItem);

        root.addEventListener("dragleave", (e) => {
            if (!root.contains(e.relatedTarget)) clearDropIndicators();
        });

        list.appendChild(root);

        //Restore open state
        list.querySelectorAll('.kl-tree-node[data-kl-idx]').forEach(node => {
            const idx = node.dataset.klIdx;
            if (openItems.has(idx)) {
                const det = node.querySelector(':scope > details');
                if (det) det.open = true;
            }
            node.querySelectorAll('.kl-tree-subgroup').forEach(sub => {
                const label = sub.querySelector('summary')?.textContent;
                if (openSubgroups.has(`${idx}:${label}`)) sub.open = true;
            });
        });

        this._applySelectionClasses();
    }

    _attachKeyLayoutDragHandles() {
        const container = document.getElementById("preview-keyboard");
        if (!container || !this.keyLayoutMode) return;

        container.querySelectorAll(".kl-edge-handle, .kl-delete-btn").forEach(el => el.remove());

        const children = Array.from(container.children);
        const defIndices = [];
        for (let i = 0; i < this.keyLayoutDefs.length; i++) {
            if (this.keyLayoutDefs[i].type !== "$") defIndices.push(i);
        }

        const sidebarList = document.getElementById("klElementList");
        children.forEach((child, ci) => {
            const defIdx = defIndices[ci];
            if (defIdx == null) return;
            child.dataset.klIdx = String(defIdx);
            const isCanvas = child.classList.contains("mousepad-wrap") || child.classList.contains("joystick-wrap") || child.classList.contains("input-history-wrap");
            if (isCanvas) {
                child.style.pointerEvents = "auto";
            } else {
                child.style.overflow = "visible";
            }

            child.addEventListener("mouseenter", () => {
                const sNode = sidebarList?.querySelector(`.kl-tree-node[data-kl-idx="${defIdx}"]`);
                if (sNode) { sNode.classList.add("kl-hover-highlight"); sNode.scrollIntoView({ block: "nearest" }); }
            });
            child.addEventListener("mouseleave", () => {
                sidebarList?.querySelector(`.kl-tree-node[data-kl-idx="${defIdx}"]`)?.classList.remove("kl-hover-highlight");
            });

            const del = document.createElement("button");
            del.className = "kl-delete-btn";
            del.style.position = "absolute";

            if (isCanvas) { del.style.top = "4px"; del.style.right = "4px"; }

            del.textContent = "x";
            del.title = "remove";
            del.addEventListener("pointerdown", (e) => {
                e.stopPropagation();
                e.preventDefault();
                this.keyLayoutDefs.splice(defIdx, 1);
                this._removeIndexAndShiftSelection(defIdx);
                this._commitKeyLayoutDefs();
            });
            child.appendChild(del);

            child.addEventListener("dblclick", (e) => {
                if (e.target.classList.contains("kl-edge-handle") || e.target.classList.contains("kl-delete-btn")) return;
                e.stopPropagation();
                const def = this.keyLayoutDefs[defIdx];
                if (!("label" in def)) return;
                const input = document.createElement("input");
                input.type = "text";
                input.className = "kl-inline-label-edit";
                input.value = def.label || "";
                input.style.cssText = "position:absolute;inset:0;width:100%;height:100%;background:rgba(0,0,0,0.75);color:#fff;border:2px solid var(--active);border-radius:4px;text-align:center;font:inherit;font-size:12px;z-index:300;box-sizing:border-box;padding:0 4px;";
                child.appendChild(input);
                input.focus();
                input.select();
                const commit = () => {
                    def.label = input.value || def.label;
                    input.remove();
                    this._commitKeyLayoutDefs();
                };
                input.addEventListener("blur", commit);
                input.addEventListener("keydown", (ev) => { if (ev.key === "Enter") { ev.preventDefault(); input.blur(); } if (ev.key === "Escape") { input.remove(); } });
            });

            //scale handles
            const edgeInset = isCanvas ? "2px" : "-3px";
            const edges = [
                { side: "right", cursor: "ew-resize", style: `position:absolute;right:${edgeInset};top:15%;width:6px;height:70%;cursor:ew-resize;` },
                { side: "bottom", cursor: "ns-resize", style: `position:absolute;bottom:${edgeInset};left:15%;height:6px;width:70%;cursor:ns-resize;` },
                { side: "left", cursor: "ew-resize", style: `position:absolute;left:${edgeInset};top:15%;width:6px;height:70%;cursor:ew-resize;` },
                { side: "top", cursor: "ns-resize", style: `position:absolute;top:${edgeInset};left:15%;height:6px;width:70%;cursor:ns-resize;` },
            ];
            for (const edge of edges) {
                const handle = document.createElement("div");
                handle.className = `kl-edge-handle kl-edge-handle--${edge.side}`;
                handle.style.cssText = edge.style + "z-index:150;";
                handle.addEventListener("pointerdown", (e) => {
                    if (e.button !== 0) return;
                    e.preventDefault();
                    e.stopPropagation();
                    handle.setPointerCapture(e.pointerId);
                    child.style.setProperty("transition", "none", "important");
                    const def = this.keyLayoutDefs[defIdx];
                    this._klDragState = {
                        mode: `resize-${edge.side}`,
                        defIdx, startX: e.clientX, startY: e.clientY,
                        origW: def.w, origH: def.h, origX: def.x, origY: def.y,
                        child,
                    };
                });
                child.appendChild(handle);
            }

            //drag
            child.addEventListener("pointerdown", (e) => {
                if (e.button !== 0) return; //right-click opens the context menu instead of arming a drag
                if (e.target.classList.contains("kl-edge-handle") || e.target.classList.contains("kl-delete-btn") || e.target.classList.contains("kl-inline-label-edit")) return;
                e.preventDefault();
                child.setPointerCapture(e.pointerId);
                child.style.setProperty("transition", "none", "important");
                
                if (!this.selectedIndices.has(defIdx)) {
                    this._selectOnly(defIdx);
                }

                const def = this.keyLayoutDefs[defIdx];
                const groupIndices = this.selectedIndices.has(defIdx) ? this.selectedIndices : new Set([defIdx]);
                const groupOrigins = new Map();
                for (const gIdx of groupIndices) {
                    const gDef = this.keyLayoutDefs[gIdx];
                    if (!gDef) continue;
                    const gChild = gIdx === defIdx ? child : container.querySelector(`[data-kl-idx="${gIdx}"]`);
                    if (!gChild) continue;
                    groupOrigins.set(gIdx, { x: gDef.x, y: gDef.y, child: gChild });
                }

                this._klDragState = {
                    mode: "move",
                    defIdx, startX: e.clientX, startY: e.clientY,
                    origX: def.x, origY: def.y,
                    child,
                    groupOrigins,
                };
            });
        });

        this._applySelectionClasses();
    }

    _getPreviewContentScale() {
        if (this._previewZoomSlider) {
            const z = parseInt(this._previewZoomSlider.value) / 100;
            if (z > 0) return z;
        }
        return 0.75;
    }

    _onKlPointerMove(e) {
        if (this._klMarquee) {
            this._updateKlMarquee(e);
            return;
        }
        const ds = this._klDragState;
        if (!ds) return;
        const scale = this._getPreviewContentScale();
        const dx = (e.clientX - ds.startX) / scale;
        const dy = (e.clientY - ds.startY) / scale;
        const U = 50, MIN = 0.25;
        const gridPx = this._klGridPx || 0;
        const snap = (v, g) => g > 0 ? Math.round(v / g) * g : Math.round(v);
        const snapW = (px, g) => g > 0 ? Math.max(MIN * U, Math.round(px / g) * g) / U : Math.max(MIN, Math.round(px) / U);
        const isCanvasWrap = ds.child.classList.contains("mousepad-wrap") || ds.child.classList.contains("joystick-wrap") || ds.child.classList.contains("input-history-wrap");

        if (ds.mode === "move") {
            const newX = snap(ds.origX + dx, gridPx);
            const newY = snap(ds.origY + dy, gridPx);
            ds.child.style.left = `${newX}px`;
            ds.child.style.top = `${newY}px`;
            ds._pendingX = newX;
            ds._pendingY = newY;

            if (ds.groupOrigins && ds.groupOrigins.size > 1) {
                const deltaX = newX - ds.origX;
                const deltaY = newY - ds.origY;
                for (const [gIdx, origin] of ds.groupOrigins) {
                    if (gIdx === ds.defIdx) continue;
                    origin.child.style.left = `${origin.x + deltaX}px`;
                    origin.child.style.top = `${origin.y + deltaY}px`;
                }
            }
        } else if (ds.mode === "resize-right") {
            const newW = snapW(ds.origW * U + dx, gridPx);
            ds.child.style.setProperty("--key-width", `${newW * U}px`);
            if (isCanvasWrap) ds.child.style.width = `${newW * U}px`;
            ds._pendingW = newW;
        } else if (ds.mode === "resize-bottom") {
            const newH = snapW(ds.origH * U + dy, gridPx);
            ds.child.style.setProperty("--key-height-modifier", String(newH));
            if (isCanvasWrap) ds.child.style.height = `${newH * U}px`;
            ds._pendingH = newH;
        } else if (ds.mode === "resize-left") {
            const newW = snapW(ds.origW * U - dx, gridPx);
            const newX = snap(ds.origX + ds.origW * U - newW * U, gridPx);
            ds.child.style.left = `${newX}px`;
            ds.child.style.setProperty("--key-width", `${newW * U}px`);
            if (isCanvasWrap) ds.child.style.width = `${newW * U}px`;
            ds._pendingW = newW;
            ds._pendingX = newX;
        } else if (ds.mode === "resize-top") {
            const newH = snapW(ds.origH * U - dy, gridPx);
            const newY = snap(ds.origY + ds.origH * U - newH * U, gridPx);
            ds.child.style.top = `${newY}px`;
            ds.child.style.setProperty("--key-height-modifier", String(newH));
            if (isCanvasWrap) ds.child.style.height = `${newH * U}px`;
            ds._pendingH = newH;
            ds._pendingY = newY;
        }
    }

    _onKlPointerUp() {
        if (this._klMarquee) {
            this._finishKlMarquee();
            return;
        }
        const ds = this._klDragState;
        if (!ds) return;
        this._klDragState = null;
        ds.child.style.removeProperty("transition");
        const def = this.keyLayoutDefs[ds.defIdx];
        if (!def) return;

        let changed = false;
        if (ds.mode === "move" && ds._pendingX != null) {
            if (ds.groupOrigins && ds.groupOrigins.size > 1) {
                const deltaX = ds._pendingX - ds.origX;
                const deltaY = ds._pendingY - ds.origY;
                for (const [gIdx, origin] of ds.groupOrigins) {
                    const gDef = this.keyLayoutDefs[gIdx];
                    if (!gDef) continue;
                    gDef.x = origin.x + deltaX;
                    gDef.y = origin.y + deltaY;
                }
            } else {
                def.x = ds._pendingX; def.y = ds._pendingY;
            }
            changed = true;
        } else if (ds.mode === "resize-right" && ds._pendingW != null) {
            def.w = ds._pendingW; changed = true;
        } else if (ds.mode === "resize-bottom" && ds._pendingH != null) {
            def.h = ds._pendingH; changed = true;
        } else if (ds.mode === "resize-left" && ds._pendingW != null) {
            def.w = ds._pendingW; def.x = ds._pendingX; changed = true;
        } else if (ds.mode === "resize-top" && ds._pendingH != null) {
            def.h = ds._pendingH; def.y = ds._pendingY; changed = true;
        }
        if (changed) this._commitKeyLayoutDefs();
    }

    _setupSidebarToggles() {
        const THRESHOLD = 960;
        const cfg = document.getElementById("configurator");
        const panels = [
            { sidebarId: "cfg-sidebar", dir: "left", stripId: "leftPanelToggle" },
            { sidebarId: "cfg-layout-sidebar", dir: "right", stripId: "rightPanelToggle" },
        ];

        panels.forEach(p => {
            p.el = document.getElementById(p.sidebarId);
            p.strip = document.getElementById(p.stripId);
            p.manualOpen = false;

            p.strip.addEventListener("click", () => {
                const narrow = cfg.offsetWidth < THRESHOLD;
                const willCollapse = !p.el.classList.contains("collapsed");
                p.el.classList.toggle("collapsed");
                if (narrow) p.manualOpen = !willCollapse;
                this._updatePanelToggleArrow(p);
                this._animatePanelToggles(panels, cfg);
            });

            this._updatePanelToggleArrow(p);
        });

        new ResizeObserver(([entry]) => {
            const narrow = entry.contentRect.width < THRESHOLD;
            panels.forEach(p => {
                if (narrow && !p.manualOpen) {
                    p.el.classList.add("collapsed");
                } else if (!narrow) {
                    p.el.classList.remove("collapsed");
                    p.manualOpen = false;
                }
                this._updatePanelToggleArrow(p);
            });
            this._animatePanelToggles(panels, cfg);
        }).observe(cfg);

        requestAnimationFrame(() => this._positionPanelToggles(panels, cfg));
    }

    _animatePanelToggles(panels, cfg) {
        const end = performance.now() + 200;
        const tick = (now) => {
            this._positionPanelToggles(panels, cfg);
            if (now < end) requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
    }

    _positionPanelToggles(panels, cfg) {
        const cfgRect = cfg.getBoundingClientRect();
        panels.forEach(({ el, strip, dir }) => {
            const r = el.getBoundingClientRect();
            if (dir === "left") {
                strip.style.left = (r.right - cfgRect.left) + "px";
                strip.style.right = "";
            } else {
                strip.style.right = (cfgRect.right - r.left) + "px";
                strip.style.left = "";
            }
        });
    }

    _updatePanelToggleArrow({ strip, el, dir }) {
        const col = el.classList.contains("collapsed");
        strip.textContent = dir === "left" ? (col ? "›" : "‹") : (col ? "‹" : "›");
    }
}