const SCROLL_HISTORY_PULSE_MS = 80;

export class OverlayVisualiser {
    constructor(utils, layoutParser, keyLayoutParser = null) {
        this.utils = utils;
        this.keyLayoutParser = keyLayoutParser;
        this.previewElements = null;
        this.activeKeys = new Set();
        this.activeMouseButtons = new Set();
        this.activeGamepadButtons = new Set();
        this.activeElements = new Set();
        this.scrollerAliases = new Map();
        this.currentScrollCount = 0;
        this.lastScrollDirection = null;
        this.scrollTimeout = null;

        this.analogMode = false;
        this.analogTargetDepths = {};
        this.analogCurrentDepths = {};
        this.analogRafId = null;
        this._analogRafLoop = this._analogRafLoop.bind(this);
        this._digitalPressKeys = new Set();

        this.mousePadCanvas = null;
        this.mousePadCtx = null;
        this.mousePadTrail = [];
        this.mousePadCursorX = null;
        this.mousePadCursorY = null;
        this.mousePadRafId = null;
        this.MOUSEPAD_TRAIL_MS = 600;
        this.MOUSEPAD_TRAIL_PX = 2.5;
        this.MOUSEPAD_SENSITIVITY = 1.0;
        this.MOUSEPAD_MODE = "wrap";
        this.MOUSEPAD_TRAIL_LENGTH = 150;
        this.MOUSEPAD_M1_HIGHLIGHT = false;
        this.MOUSEPAD_BG_TEXTURE = "";
        this.MOUSEPAD_TEXTURE_ZOOM = 1;
        this.MOUSEPAD_TEXTURE_OPACITY = 1;
        this.MOUSEPAD_SHOW_DISTANCE = false;
        this.MOUSEPAD_DPI = 400;
        this.MOUSEPAD_RESET_DISTANCE_AFTER_FADE = false;
        this._mousePadTotalDistancePx = 0;
        this.MOUSEPAD_PAN_X = 0;
        this.MOUSEPAD_PAN_Y = 0;
        this._mousePadRafLoop = this._mousePadRafLoop.bind(this);
        this._mousePadTextureImg = null;
        this._mousePadTexturePattern = null;
        this._mousePadTextureTintCanvas = null;
        this._mousePadVideoEl = null;
        this._mousePadWasLiveTrail = false;
        this._mousePadTextureAnimated = false;

        this._mousePadGifDecoder = null;
        this._mousePadGifFrame = null;
        this._mousePadGifFrameIndex = 0;
        this._mousePadGifFrameCount = 0;
        this._mousePadGifTimer = null;

        this._activeColorRGB = null;

        this._joystickCanvases = {};
        this._joystickRafLoops = {};

        this._historyCanvases = {};
        this._historyRafLoops = {};
        this._historyByKey = new Map();
        this._historyHeld = new Set();

        this._moveToTopZCounter = 10000;
    }

    updateElementState(el, keyName, isActive, activeSet) {
        if (isActive) {
            if (this.activeElements.has(el)) { activeSet.add(keyName); return; }
            const wasKeyActive = activeSet.has(keyName);

            el.classList.add("active");
            this.activeElements.add(el);
            const topEl = el.closest("[data-base-z-index]");
            if (topEl?.dataset.moveToTop === "1") topEl.style.zIndex = String(++this._moveToTopZCounter);

            if (this.analogMode && (keyName.startsWith("key_") || keyName === "gp_lt" || keyName === "gp_rt")) {
                el.classList.add("analog-key");
                if (this.keyLegendMode === "inverting") {
                    const primary = el.querySelector(".key-label-primary");
                    if (primary) primary.style.setProperty("color", this.inactiveColor, "important");
                }
                if (!(this.analogTargetDepths[keyName] > 0)) {
                    this.setAnalogDepthTarget(keyName, 1.0);
                    this._digitalPressKeys.add(keyName);
                }
            } else if (keyName === "gp_lt" || keyName === "gp_rt") {
                el.classList.add("analog-key");
            } else {
                const pressScale = this._pressScaleFor(el);
                const scaleY = pressScale || 1.05;
                const scaleX = pressScale > 1 ? this._getPressScale(el, pressScale) : scaleY;
                el.style.setProperty("transform", `scale(${scaleX}, ${scaleY})`, "important");
            }
            activeSet.add(keyName);
            if (!wasKeyActive) this.noteInput(keyName, true);
        } else {
            el.classList.remove("active", "analog-key");
            this.activeElements.delete(el);
            const topElOff = el.closest("[data-base-z-index]");
            if (topElOff?.dataset.moveToTop === "1") topElOff.style.zIndex = topElOff.dataset.baseZIndex;

            if (this.analogMode && (keyName.startsWith("key_") || keyName === "gp_lt" || keyName === "gp_rt")) {
                el.style.setProperty("transform", "scale(1)", "important");
                el.querySelector(".key-label-primary")?.style.removeProperty("color");
                const inv = el.querySelector(".key-label-inverted");
                if (inv) inv.style.clipPath = "inset(100% 0 0 0)";
                if (this._digitalPressKeys.delete(keyName)) {
                    delete this.analogCurrentDepths[keyName];
                    delete this.analogTargetDepths[keyName];
                    this._renderAnalogDepth(keyName, 0);
                }
            } else if (keyName === "gp_lt" || keyName === "gp_rt") {
                el.style.setProperty("transform", "scale(1)", "important");
                el.querySelector(".key-label-primary")?.style.removeProperty("color");
                const inv = el.querySelector(".key-label-inverted");
                if (inv) inv.style.clipPath = "inset(100% 0 0 0)";
            } else {
                el.style.removeProperty("transform");
            }

            const map = this.previewElements?.keyElements.get(keyName) || this.previewElements?.mouseElements.get(keyName) || this.previewElements?.gamepadElements?.get(keyName);
            if (map && !map.some(e => this.activeElements.has(e))) {
                activeSet.delete(keyName);
                this.noteInput(keyName, false);
            }
        }
    }

    noteInput(keyName, isPress) {
        if (!keyName) return;
        
        if (isPress) {
            if (this._historyHeld.has(keyName)) return;
            this._historyHeld.add(keyName);
        } else if (!this._historyHeld.delete(keyName)) {
            return;
        }
        
        this._recordHistoryEdge(keyName, isPress);
    }

    noteScroll(dir) {
        if (!dir) return;
        const keyName = dir < 0 ? "scroll_up" : "scroll_down";
        const instances = this._historyByKey.get(keyName);
        
        if (!instances?.length) return;
        
        const now = performance.now();
        
        for (const state of instances) {
            let last = null;
            
            for (let i = state.log.length - 1; i >= 0; i--) {
                if (state.log[i].key === keyName) { last = state.log[i]; break; }
            }
            
            if (last && last.end !== null && last.end >= now) last.end = now + SCROLL_HISTORY_PULSE_MS;
            else state.log.push({ key: keyName, start: now, end: now + SCROLL_HISTORY_PULSE_MS });
            if (!state.rafId) state.rafId = requestAnimationFrame(this._historyRafLoops[state.historyId]);
        }
    }

    releaseHeldInputs() {
        for (const keyName of this._historyHeld) this._recordHistoryEdge(keyName, false);
        this._historyHeld.clear();
    }

    _recordHistoryEdge(keyName, isPress) {
        const instances = this._historyByKey.get(keyName);
        if (!instances?.length) return;
        const now = performance.now();
        for (const state of instances) {
            if (isPress) {
                state.log.push({ key: keyName, start: now, end: null });
            } else {
                for (let i = state.log.length - 1; i >= 0; i--) {
                    if (state.log[i].key === keyName && state.log[i].end === null) {
                        state.log[i].end = now;
                        break;
                    }
                }
            }
            if (!state.rafId) state.rafId = requestAnimationFrame(this._historyRafLoops[state.historyId]);
        }
    }

    _getPressScale(el, pressScale = this._pressScaleFor(el)) {
        const style = getComputedStyle(el);
        const keyWidth = parseFloat(style.getPropertyValue("--key-width")) || 50;
        const modifier = parseFloat(style.getPropertyValue("--key-width-modifier")) || 1;
        return 1 + (pressScale - 1) * 50 / Math.max(keyWidth * modifier, 25);
    }

    //press scale of one element: its style override if it has one, otherwise the global slider
    _pressScaleFor(el) {
        if (el?.classList && this._overridePressScales?.size) {
            for (const cls of el.classList) {
                const v = this._overridePressScales.get(cls);
                if (v != null) return v;
            }
        }
        return this.pressScaleValue;
    }

    applyStyles(opts) {
        this._cachedOpts = opts;
        const key_press_scalevalue = parseInt(opts.key_press_scale) / 100;
        const animDuration = `${0.15 * (100 / parseInt(opts.key_animation_speed))}s`;
        const activeColorRgb = this.utils.hexToRgba(opts.key_glow_color, 1);
        const activeColorForGradient = activeColorRgb.replace(/, [\d.]+?\)/, ", 0.3)");
        const fontWeight = opts.key_bold_font ? 999 : 1;
        this.fontWeight = fontWeight;
        const gapModifier = (opts.key_gap_scale / 100).toFixed(2);

        this.pressScaleValue = key_press_scalevalue;
        this.animDuration = animDuration;
        this.scrollHoldMs = Math.round(250 * (100 / parseInt(opts.key_animation_speed)));
        this.activeColor = opts.key_glow_color;
        this.activeBgColor = opts.key_active_bg_color;
        this.key_inactive_bg_color = opts.key_inactive_bg_color;
        this.inactiveColor = opts.key_inactive_font_color;
        this.outlineColor = opts.key_outline_color;
        this.fontColor = opts.key_active_font_color;
        this.outlineScalePressed = parseFloat(opts.key_outline_width_pressed ?? opts.outlineScalePressed ?? 1);
        this.outlineScaleUnpressed = parseFloat(opts.key_outline_width_idle ?? opts.outlineScaleUnpressed ?? 1);
        this.borderRadius = parseFloat(opts.key_border_radius_idle ?? 8);
        this.pressedRadius = parseFloat(opts.key_border_radius_pressed ?? opts.key_border_radius_idle ?? 8);
        this.keyLegendMode = opts.analog_legend_fill_mode || "fading";
        this.forceDisableAnalog = opts.analog_force_disable === true || opts.analog_force_disable === "true" || opts.analog_force_disable === "1";
        this.analogDisplayMode = opts.analog_display_mode || "fill";
        this.analogSmoothing = opts.analog_smoothing === true || opts.analog_smoothing === "true" || opts.analog_smoothing === "1";
        this.gamepadDeadzone = parseFloat(opts.gamepad_deadzone) / 100 || 0.03;
        this.gamepadInvertX = opts.gamepad_invert_x === true || opts.gamepad_invert_x === "true" || opts.gamepad_invert_x === "1";
        this.gamepadInvertY = opts.gamepad_invert_y === true || opts.gamepad_invert_y === "true" || opts.gamepad_invert_y === "1";

        this.MOUSEPAD_TRAIL_MS = opts.mouse_trail_fade_duration != null ? parseInt(opts.mouse_trail_fade_duration) : 600;
        this.MOUSEPAD_SENSITIVITY = (parseInt(opts.mouse_trail_sensitivity) || 100) / 100;
        this.MOUSEPAD_MODE = opts.mouse_trail_mode || "wrap";
        this.MOUSEPAD_TRAIL_LENGTH = parseInt(opts.mouse_trail_length) || 150;
        this.MOUSEPAD_M1_HIGHLIGHT = opts.mouse_trail_highlight_m1 === true || opts.mouse_trail_highlight_m1 === "true" || opts.mouse_trail_highlight_m1 === "1";
        this.MOUSEPAD_SHOW_DISTANCE = opts.mouse_show_distance === true || opts.mouse_show_distance === "true" || opts.mouse_show_distance === "1";
        this.MOUSEPAD_DPI = parseInt(opts.mouse_distance_dpi) || 400;
        this.MOUSEPAD_RESET_DISTANCE_AFTER_FADE = opts.mouse_reset_distance_after_fade === true || opts.mouse_reset_distance_after_fade === "true" || opts.mouse_reset_distance_after_fade === "1";

        const newTextureUrl = opts.mouse_pad_texture_url || "";
        const newTextureZoom = parseFloat(opts.mouse_pad_texture_zoom) || 1;
        this.MOUSEPAD_TEXTURE_OPACITY = Math.min(1, Math.max(0, parseFloat(opts.mouse_pad_texture_opacity) ?? 1));
        if (newTextureUrl !== this.MOUSEPAD_BG_TEXTURE || newTextureZoom !== this.MOUSEPAD_TEXTURE_ZOOM) {
            this.MOUSEPAD_BG_TEXTURE = newTextureUrl;
            this.MOUSEPAD_TEXTURE_ZOOM = newTextureZoom;
            this._mousePadTextureImg = null;
            this._mousePadTexturePattern = null;
            this._mousePadTextureTintCanvas = null;
            this._mousePadTextureAnimated = false;
            if (this._mousePadVideoEl) {
                this._mousePadVideoEl.pause();
                this._mousePadVideoEl.src = "";
                this._mousePadVideoEl._domNode?.remove();
                this._mousePadVideoEl = null;
            }
            clearTimeout(this._mousePadGifTimer);
            this._mousePadGifFrame?.close();
            this._mousePadGifFrame = null;
            this._mousePadGifDecoder?.close?.();
            this._mousePadGifDecoder = null;
            if (newTextureUrl) {
                const ext = (newTextureUrl.split("?")[0].toLowerCase().match(/\.(\w+)$/) || [])[1] || "";
                const isVideo = ext === "mp4" || ext === "webm" || ext === "ogg";
                const isGif = ext === "gif" && typeof ImageDecoder !== "undefined";
                if (isVideo) {
                    const video = document.createElement("video");
                    video.muted = true;
                    video.autoplay = true;
                    video.loop = true;
                    video.playsInline = true;
                    video.crossOrigin = "anonymous";
                    const node = document.createElement("div");
                    node.style.cssText = "position:fixed;left:-9999px;top:-9999px;pointer-events:none";
                    node.appendChild(video);
                    document.body.appendChild(node);
                    video._domNode = node;
                    video.src = newTextureUrl;
                    video.play().catch(() => { });
                    this._mousePadVideoEl = video;
                    this._mousePadTextureAnimated = true;
                    if (!this.mousePadRafId && this.mousePadCtx)
                        this.mousePadRafId = requestAnimationFrame(this._mousePadRafLoop);
                } else if (isGif) {
                    this._mousePadLoadGif(newTextureUrl);
                } else {
                    const img = new Image();
                    img.crossOrigin = "anonymous";
                    img.onload = () => {
                        if (newTextureUrl !== this.MOUSEPAD_BG_TEXTURE) return;
                        this._mousePadTextureImg = img;
                        this._mousePadTexturePattern = null;
                        this._mousePadTextureTintCanvas = null;
                        if (!this.mousePadRafId && this.mousePadCtx)
                            this.mousePadRafId = requestAnimationFrame(this._mousePadRafLoop);
                    };
                    img.onerror = () => { this._mousePadTextureImg = null; };
                    img.src = newTextureUrl;
                }
            }
        }

        const hex = opts.key_glow_color.replace("#", "");
        this._activeColorRGB = [parseInt(hex.slice(0, 2), 16), parseInt(hex.slice(2, 4), 16), parseInt(hex.slice(4, 6), 16)];

        this.utils.applyFontStyles(opts.key_font_family);
        this._fontFamilyKey = opts.key_font_family || "";

        let styleEl = document.getElementById("dynamic-styles");
        if (!styleEl) {
            styleEl = document.createElement("style");
            styleEl.id = "dynamic-styles";
            document.head.appendChild(styleEl);
        }

        const activeTransform = this.analogMode ? "scaleX(1) scaleY(1)" : `scaleX(${key_press_scalevalue}) scaleY(${key_press_scalevalue})`;
        const transitionStyle = (this.analogMode && this.analogDisplayMode !== "percent")
            ? `color ${animDuration} cubic-bezier(0.4,0,0.2,1), border-color ${animDuration} cubic-bezier(0.4,0,0.2,1), box-shadow ${animDuration} cubic-bezier(0.4,0,0.2,1)`
            : `transform ${animDuration} cubic-bezier(0.4,0,0.2,1), border-radius ${animDuration} cubic-bezier(0.4,0,0.2,1), color ${animDuration} cubic-bezier(0.4,0,0.2,1), border-color ${animDuration} cubic-bezier(0.4,0,0.2,1), box-shadow ${animDuration} cubic-bezier(0.4,0,0.2,1), background ${animDuration} cubic-bezier(0.4,0,0.2,1), border-width ${animDuration} cubic-bezier(0.4,0,0.2,1)`;

        const fontColorInt = parseInt(opts.key_active_font_color.replace("#", ""), 16);
        const shadowColor = (fontColorInt > 0xFFFFFF / 2 ? "#000000" : "#ffffff") + "ff";
        const textShadow = `1px 0 1px ${shadowColor}, -1px 0 1px ${shadowColor}, 0 1px 2px ${shadowColor}, 0 -1px 1px ${shadowColor}`;

        styleEl.textContent = `
            :root {
                --active-color: ${opts.key_glow_color};
                --font-weight: ${fontWeight};
                --gap-modifier: ${gapModifier};
                --press-expansion: ${key_press_scalevalue - 1};
            }
            .key, .mouse-btn, .scroll-display {
                border-radius: ${opts.key_border_radius_idle}px !important;
                color: ${opts.key_inactive_font_color} !important;
                background: ${opts.key_inactive_bg_color} !important;
                background-clip: padding-box !important;
                border-color: ${opts.key_outline_color} !important;
                transition: ${transitionStyle} !important;
                position: relative;
                font-weight: ${fontWeight} !important;
                display: flex !important;
                align-items: center !important;
                justify-content: center !important;
                border-width: ${opts.key_outline_width_idle ?? 1}px !important;
                transform: translateY(0) scaleX(1) scaleY(1) !important;
            }
            .key, .mouse-btn { overflow: hidden; }
            .scroll-display { overflow: visible !important; }
            .key, .mouse-btn { z-index: 1; isolation: isolate; }
            .key > *, .mouse-btn > * { position: relative; z-index: 2; }
            .key-label-primary {
                display: flex;
                align-items: center;
                justify-content: center;
                width: 100%; height: 100%;
            }
            .key-label-inverted {
                display: flex;
                align-items: center;
                justify-content: center;
                position: absolute;
                inset: 0;
                color: ${opts.key_active_font_color} !important;
                clip-path: inset(100% 0 0 0);
                pointer-events: none;
                z-index: 3;
            }
            .key.active, .mouse-btn.active, .scroll-display.active {
                border-radius: ${opts.key_border_radius_pressed ?? opts.key_border_radius_idle}px !important;
                color: ${opts.key_active_font_color} !important;
                transform: ${activeTransform} !important;
                border-color: ${opts.key_glow_color} !important;
                box-shadow: 0 0 ${opts.key_glow_radius}px ${opts.key_glow_color} !important;
                border-width: ${opts.key_outline_width_pressed ?? 1}px !important;
            }
            .key.active:not(.analog-key), .mouse-btn.active:not(.analog-key), .scroll-display.active:not(.analog-key) {
                background: ${opts.key_active_bg_color} !important;
            }
            .key.active::before, .mouse-btn.active::before, .scroll-display.active::before {
                background: linear-gradient(135deg, ${activeColorForGradient}, ${activeColorForGradient}) !important;
            }
            .key img, .mouse-btn img, .scroll-display img {
                max-width: 200% !important; max-height: 200% !important;
                width: auto !important; height: auto !important;
                object-fit: contain !important; display: block !important;
                margin: auto !important; pointer-events: none !important;
                position: relative; z-index: 2;
            }
            .scroll-arrow img { max-width: 90% !important; max-height: 90% !important; }
            .mouse-btn.mouse-side { padding: 5px; }
            .mouse-btn.mouse-side span {
                background: ${opts.key_inactive_bg_color} !important;
                border-color: ${opts.key_outline_color} !important;
                color: ${opts.key_inactive_font_color} !important;
                width: 18px !important;
                transition: all ${animDuration} cubic-bezier(0.4,0,0.2,1) !important;
                display: flex !important;
                align-items: center !important;
                justify-content: center !important;
            }
            .mouse-btn.mouse-side span.active {
                border-color: ${opts.key_glow_color} !important;
                box-shadow: 0 0 ${opts.key_glow_radius}px ${opts.key_glow_color} !important;
                color: ${opts.key_active_font_color} !important;
                background: ${opts.key_active_bg_color} !important;
                transform: scale(${key_press_scalevalue}) !important;
            }
            .scroll-count {
                color: ${opts.key_active_font_color} !important;
                display: ${opts.scroll_hide_combo ? "none" : "flex"} !important;
                font-weight: ${fontWeight} !important;
                text-shadow: ${textShadow} !important;
            }
            .mouse-section { display: ${opts.hide_mouse ? "none" : "flex"} !important; }
            .analog-depth-pct {
                position: absolute;
                bottom: 2px;
                right: 3px;
                font-size: 13.5px;
                line-height: 1;
                opacity: 0;
                pointer-events: none;
                z-index: 4;
                font-variant-numeric: tabular-nums;
                color: inherit;
                transition: opacity 0.15s;
            }
            .analog-depth-pct.visible { opacity: 0.8; }
        `;
    }

    _styleOverrideCssRules(overrideClass, style) {
        if (!style || !Object.keys(style).length) return "";
        const sel = `.${overrideClass}`;

        const idle = [];
        if (style.key_border_radius_idle != null) idle.push(`border-radius: ${style.key_border_radius_idle}px !important;`);
        if (style.key_inactive_bg_color) idle.push(`background: ${style.key_inactive_bg_color} !important;`);
        if (style.key_outline_color) idle.push(`border-color: ${style.key_outline_color} !important;`);
        if (style.key_inactive_font_color) idle.push(`color: ${style.key_inactive_font_color} !important;`);
        if (style.key_outline_width_idle != null) idle.push(`border-width: ${style.key_outline_width_idle}px !important;`);

        const active = [];
        if (style.key_border_radius_pressed != null) active.push(`border-radius: ${style.key_border_radius_pressed}px !important;`);
        if (style.key_glow_color) active.push(`border-color: ${style.key_glow_color} !important;`);
        if (style.key_glow_color || style.key_glow_radius != null) {
            const glowRadius = style.key_glow_radius ?? this._cachedOpts?.key_glow_radius ?? 24;
            const glowColor = style.key_glow_color || this._cachedOpts?.key_glow_color || "#ffffff";
            active.push(`box-shadow: 0 0 ${glowRadius}px ${glowColor} !important;`);
        }
        if (style.key_outline_width_pressed != null) active.push(`border-width: ${style.key_outline_width_pressed}px !important;`);
        if (style.key_press_scale != null && !this.analogMode) {
            const s = parseFloat(style.key_press_scale) / 100;
            active.push(`transform: scaleX(${s}) scaleY(${s}) !important;`);
        }
        if (style.key_active_font_color) active.push(`color: ${style.key_active_font_color} !important;`);
        if (style.key_active_bg_color) active.push(`background: ${style.key_active_bg_color} !important;`);

        let css = "";
        if (idle.length) css += `${sel}.key, ${sel}.scroll-display { ${idle.join(" ")} }\n`;
        if (active.length) css += `${sel}.key.active, ${sel}.scroll-display.active { ${active.join(" ")} }\n`;
        return css;
    }

    createKeyOrButtonElement(elementDef) {
        const el = document.createElement("div");
        el.className = "key" + (elementDef.class ? " " + elementDef.class : "");
        el.dataset.key = elementDef.key;

        if (elementDef.label != null) {
            const primary = document.createElement("span");
            primary.className = "key-label-primary";
            primary.innerHTML = elementDef.label;
            el.appendChild(primary);

            const inverted = document.createElement("span");
            inverted.className = "key-label-inverted";
            inverted.innerHTML = elementDef.label;
            el.appendChild(inverted);
        }
        return el;
    }

    createScrollDisplay(labels, customClass) {
        const scrollDisplay = document.createElement("div");
        scrollDisplay.className = "scroll-display" + (customClass ? " " + customClass : "");
        scrollDisplay.id = "scrolldisplay";
        scrollDisplay.dataset.button = "mouse_middle";
        scrollDisplay.dataset.defaultLabel = labels[0];
        scrollDisplay.dataset.upLabel = labels[1];
        scrollDisplay.dataset.downLabel = labels[2];

        const arrow = document.createElement("span");
        arrow.className = "scroll-arrow";
        arrow.innerHTML = labels[0];

        const count = document.createElement("span");
        count.className = "scroll-count";

        scrollDisplay.append(arrow, count);
        return { el: scrollDisplay, arrow, count };
    }

    createSideMouseButton(labelM4, labelM5, customClass) {
        const el = document.createElement("div");
        el.className = "mouse-btn mouse-side" + (customClass ? " " + customClass : "");

        const m4El = document.createElement("span");
        m4El.innerHTML = labelM4;
        m4El.dataset.key = "mouse_4";

        const m5El = document.createElement("span");
        m5El.innerHTML = labelM5;
        m5El.dataset.key = "mouse_5";

        el.append(m5El, m4El);
        return { el, m4El, m5El };
    }

    buildFromKeyLayout(container, defs) {
        if (!container) return null;

        container.innerHTML = "";
        container.style.position = "relative";

        const keyElements = new Map();
        const mouseElements = new Map();
        const gamepadElements = new Map();
        const scrollDisplays = [], scrollArrows = [], scrollCounts = [];

        this.scrollerAliases.clear();

        for (const state of Object.values(this._historyCanvases)) {
            if (state.rafId) cancelAnimationFrame(state.rafId);
        }
        this._historyCanvases = {};
        this._historyRafLoops = {};
        this._historyByKey = new Map();
        this._historyHeld = new Set();

        const register = (map, name, el) => {
            let arr = map.get(name);
            if (!arr) { arr = []; map.set(name, arr); }
            arr.push(el);
        };

        const U = 50;
        let maxRight = 0, maxBottom = 0;
        let zIdx = 0;
        let overrideCss = "";
        this._overridePressScales = new Map();

        for (const item of defs) {
            if (item.type === "$") continue;
            const zi = ++zIdx;
            const overrideClass = item.style && Object.keys(item.style).length ? `kl-override-${zi}` : "";
            if (overrideClass) overrideCss += this._styleOverrideCssRules(overrideClass, item.style);
            if (overrideClass && item.style.key_press_scale != null) {
                this._overridePressScales.set(overrideClass, parseFloat(item.style.key_press_scale) / 100);
            }

            const widthPx = item.w * U;
            const heightPx = item.h * U;
            const { x, y } = item;
            maxRight = Math.max(maxRight, x + widthPx);
            maxBottom = Math.max(maxBottom, y + heightPx);

            const baseItemType = item.type.split("|")[0];
            
            const registerScrollAliases = (el) => {
                item.type.split("|").slice(1).forEach(keyName => {
                    const map = keyName.startsWith("mouse_") ? mouseElements : keyElements;
                    register(map, keyName, el);
                    if (!keyName.startsWith("mouse_") && !el.dataset.key) el.dataset.key = keyName;
                });
            };
            switch (baseItemType) {
                case "mouse_pad": {
                    const el = this._buildMousePadElementAbs(item, x, y, widthPx, heightPx);
                    container.appendChild(el);
                    break;
                }
                case "gp_joystick_ls":
                case "gp_joystick_rs": {
                    const stickId = item.type === "gp_joystick_ls" ? "gp_ls" : "gp_rs";
                    const el = this._buildJoystickElementAbs(item, stickId, x, y, widthPx, heightPx);
                    container.appendChild(el);
                    register(gamepadElements, stickId, el);
                    break;
                }
                case "input_history": {
                    const historyId = `hist_${zi}`;
                    const el = this._buildInputHistoryElementAbs(item, historyId, x, y, widthPx, heightPx, overrideClass);
                    container.appendChild(el);
                    for (const keyName of item.trackedKeys ?? []) {
                        let arr = this._historyByKey.get(keyName);
                        if (!arr) { arr = []; this._historyByKey.set(keyName, arr); }
                        arr.push(this._historyCanvases[historyId]);
                    }
                    break;
                }
                case "scroller": {
                    const labels = item.labels ?? ["M3", "▲", "▼"];
                    const disp = this.createScrollDisplay(labels, overrideClass);
                    Object.assign(disp.el.style, { position: "absolute", left: `${x}px`, top: `${y}px` });
                    disp.el.style.setProperty("--key-width", `${widthPx}px`);
                    disp.el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(disp.el);
                    scrollDisplays.push(disp.el);
                    scrollArrows.push(disp.arrow);
                    scrollCounts.push(disp.count);
                    register(mouseElements, "mouse_middle", disp.el);
                    registerScrollAliases(disp.el);
                    item.type.split("|").slice(1).forEach((keyName, idx) => this.scrollerAliases.set(keyName, idx === 0 ? -1 : 1));
                    break;
                }
                case "scroll_updown": {
                    const labels = item.labels ?? ["▲", "▼"];
                    const disp = this.createScrollDisplay(["", labels[0], labels[1]], overrideClass);
                    Object.assign(disp.el.style, { position: "absolute", left: `${x}px`, top: `${y}px` });
                    disp.el.style.setProperty("--key-width", `${widthPx}px`);
                    disp.el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(disp.el);
                    scrollDisplays.push(disp.el);
                    scrollArrows.push(disp.arrow);
                    scrollCounts.push(disp.count);
                    registerScrollAliases(disp.el);
                    break;
                }
                case "scroll_up": {
                    const label = item.label ?? "▲";
                    const disp = this.createScrollDisplay([label, label, ""], overrideClass);
                    disp.el.dataset.scrollDir = "up";
                    Object.assign(disp.el.style, { position: "absolute", left: `${x}px`, top: `${y}px` });
                    disp.el.style.setProperty("--key-width", `${widthPx}px`);
                    disp.el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(disp.el);
                    scrollDisplays.push(disp.el);
                    scrollArrows.push(disp.arrow);
                    scrollCounts.push(disp.count);
                    registerScrollAliases(disp.el);
                    break;
                }
                case "scroll_down": {
                    const label = item.label ?? "▼";
                    const disp = this.createScrollDisplay([label, "", label], overrideClass);
                    disp.el.dataset.scrollDir = "down";
                    Object.assign(disp.el.style, { position: "absolute", left: `${x}px`, top: `${y}px` });
                    disp.el.style.setProperty("--key-width", `${widthPx}px`);
                    disp.el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(disp.el);
                    scrollDisplays.push(disp.el);
                    scrollArrows.push(disp.arrow);
                    scrollCounts.push(disp.count);
                    registerScrollAliases(disp.el);
                    break;
                }
                case "mouse_side": {
                    const labels = item.labels ?? ["M5", "M4"];
                    const side = this.createSideMouseButton(labels[0], labels[1], "");
                    Object.assign(side.el.style, { position: "absolute", left: `${x}px`, top: `${y}px` });
                    side.el.style.setProperty("--key-width", `${widthPx}px`);
                    side.el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(side.el);
                    register(mouseElements, "mouse_5", side.m5El);
                    register(mouseElements, "mouse_4", side.m4El);
                    break;
                }
                default: {
                    const keys = item.keys ?? (item.type.includes("|") ? item.type.split("|") : [item.type]);
                    const el = this.createKeyOrButtonElement({ ...item, key: keys[0], class: overrideClass });
                    el.style.position = "absolute";
                    el.style.left = `${x}px`;
                    el.style.top = `${y}px`;
                    el.style.setProperty("--key-width", `${widthPx}px`);
                    el.style.setProperty("--key-height-modifier", String(item.h));
                    container.appendChild(el);

                    for (const keyName of keys) {
                        let map;
                        if (keyName.startsWith("mouse_")) map = mouseElements;
                        else if (keyName.startsWith("gp_")) map = gamepadElements;
                        else map = keyElements;
                        register(map, keyName, el);
                    }
                    break;
                }
            }
            container.lastElementChild.style.zIndex = String(zi);
            container.lastElementChild.dataset.baseZIndex = String(zi);
            if (item.moveToTop) container.lastElementChild.dataset.moveToTop = "1";
        }

        container.style.minWidth = `${maxRight}px`;
        container.style.minHeight = `${maxBottom}px`;

        let overrideStyleEl = document.getElementById("dynamic-element-overrides");
        
        if (!overrideStyleEl) {
            overrideStyleEl = document.createElement("style");
            overrideStyleEl.id = "dynamic-element-overrides";
        }

        document.head.appendChild(overrideStyleEl);
        overrideStyleEl.textContent = overrideCss;

        return {
            keyElements, mouseElements, gamepadElements,
            scrollDisplay: scrollDisplays[0] || null,
            scrollDisplays,
            scrollArrow: scrollArrows[0] || null,
            scrollArrows,
            scrollCount: scrollCounts[0] || null,
            scrollCounts
        };
    }

    _buildMousePadElementAbs(item, x, y, widthPx, heightPx) {
        const heightMod = (heightPx / 50).toFixed(4);

        const wrap = document.createElement("div");
        wrap.className = "mousepad-wrap key";
        wrap.style.cssText = `position:absolute;left:${x}px;top:${y}px;width:${widthPx}px;height:${heightPx}px;overflow:hidden;pointer-events:none;z-index:50;box-sizing:border-box;`;
        wrap.style.setProperty("--key-width", `${widthPx}px`);
        wrap.style.setProperty("--key-height-modifier", heightMod);

        const canvas = document.createElement("canvas");
        canvas.className = "mousepad-canvas";
        canvas.id = "mouse_pad";
        canvas.style.cssText = "display:block;position:absolute;inset:0;width:100%;height:100%;pointer-events:none;";
        wrap.appendChild(canvas);

        this.mousePadCanvas = canvas;
        this.mousePadCtx = canvas.getContext("2d");
        this.mousePadTrail = [];
        this.mousePadCursorX = null;
        this.mousePadCursorY = null;

        this._mousePadResizeObserver?.disconnect();
        this._mousePadResizeObserver = new ResizeObserver(() => this._resizeMousePad());
        this._mousePadResizeObserver.observe(wrap);

        return wrap;
    }

    _buildJoystickElementAbs(item, stickId, x, y, widthPx, heightPx) {
        const heightMod = (heightPx / 50).toFixed(4);

        const wrap = document.createElement("div");
        wrap.className = "joystick-wrap";
        wrap.style.cssText = `position:absolute;left:${x}px;top:${y}px;width:${widthPx}px;height:${heightPx}px;overflow:visible;pointer-events:none;z-index:50;`;
        wrap.style.setProperty("--key-width", `${widthPx}px`);
        wrap.style.setProperty("--key-height-modifier", heightMod);

        const canvas = document.createElement("canvas");
        canvas.className = "joystick-canvas";
        canvas.dataset.stickId = stickId;
        canvas.style.cssText = "display:block;position:absolute;pointer-events:none;";
        wrap.appendChild(canvas);

        this._joystickCanvases[stickId] = {
            canvas, ctx: canvas.getContext("2d"),
            posX: 0.5, posY: 0.5,
            W: widthPx, H: heightPx,
            rafId: null,
            invertX: item.invertX ?? this.gamepadInvertX,
            invertY: item.invertY ?? this.gamepadInvertY,
            deadzone: item.deadzone != null ? item.deadzone / 100 : this.gamepadDeadzone,
        };
        this._joystickRafLoops[stickId] = this._joystickRafLoop.bind(this, stickId);

        const ro = new ResizeObserver(() => this._resizeJoystick(stickId));
        ro.observe(wrap);

        requestAnimationFrame(() => requestAnimationFrame(() => {
            this._resizeJoystick(stickId);
            if (typeof window.setDynamicScale === "function") window.setDynamicScale();
        }));

        return wrap;
    }

    _buildInputHistoryElementAbs(item, historyId, x, y, widthPx, heightPx, overrideClass) {
        const heightMod = (heightPx / 50).toFixed(4);

        const wrap = document.createElement("div");

        wrap.className = "input-history-wrap key" + (overrideClass ? " " + overrideClass : "");
        wrap.style.cssText = `position:absolute;left:${x}px;top:${y}px;width:${widthPx}px;height:${heightPx}px;overflow:hidden;pointer-events:none;z-index:50;box-sizing:border-box;`;
        wrap.style.setProperty("--key-width", `${widthPx}px`);
        wrap.style.setProperty("--key-height-modifier", heightMod);

        const canvas = document.createElement("canvas");
        canvas.className = "input-history-canvas";
        canvas.style.cssText = "display:block;position:absolute;inset:0;width:100%;height:100%;pointer-events:none;";
        wrap.appendChild(canvas);

        const style = item.style || {};
        this._historyCanvases[historyId] = {
            historyId,
            canvas, ctx: canvas.getContext("2d"),
            log: [],
            trackedKeys: item.trackedKeys ?? [],
            vertical: !!item.vertical,
            scrollSpeed: item.scrollSpeed || 200,
            highlightOverlap: !!item.highlightOverlap,
            reverseDirection: !!item.reverseDirection,
            perfectGapMs: item.perfectGapMs || 0,
            barColor: style.key_active_bg_color || this.activeBgColor,
            overlapColor: style.key_active_font_color || this.fontColor,
            perfectColor: style.key_glow_color || this.activeColor,
            W: widthPx, H: heightPx,
            rafId: null,
        };
        this._historyRafLoops[historyId] = this._historyRafLoop.bind(this, historyId);

        const ro = new ResizeObserver(() => this._resizeInputHistory(historyId));
        ro.observe(wrap);

        requestAnimationFrame(() => requestAnimationFrame(() => this._resizeInputHistory(historyId)));

        return wrap;
    }

    rebuildInterface(settings) {
        const isOverlay = document.getElementById("overlay").classList.contains("show");
        const previewKeys = document.getElementById(isOverlay ? "keyboard-target" : "preview-keyboard");
        const previewMouse = document.getElementById(isOverlay ? "mouse-target" : "preview-mouse");

        if (settings.keyLayout && this.keyLayoutParser) {
            let tuples = this.keyLayoutParser.decompressTuples(settings.keyLayout);
            if (!tuples) { try { tuples = JSON.parse(settings.keyLayout); } catch { tuples = null; } }
            if (tuples) {
                const defs = this.keyLayoutParser.parseAll(tuples);
                if (previewMouse) { previewMouse.innerHTML = ""; previewMouse.style.display = "none"; }
                if (previewKeys) previewKeys.style.display = "block";
                this.previewElements = this.buildFromKeyLayout(previewKeys, defs);
                this.restoreActiveStates();
                this.adjustScrollDisplays();
                this.adjustKeyFontSizes(parseFloat(this.outlineScaleUnpressed) || 0);
            }
        }
    }

    restoreActiveStates() {
        if (!this.previewElements) return;
        this._restoreMap(new Set(this.activeKeys), this.previewElements.keyElements, this.activeKeys);
        this._restoreMap(new Set(this.activeMouseButtons), this.previewElements.mouseElements, this.activeMouseButtons);
        if (this.previewElements.gamepadElements)
            this._restoreMap(new Set(this.activeGamepadButtons), this.previewElements.gamepadElements, this.activeGamepadButtons);
    }

    _restoreMap(oldActive, elementMap, currentActive) {
        for (const name of oldActive) {
            const elements = elementMap.get(name);
            if (!elements?.length) continue;
            for (const el of elements) {
                this.updateElementState(el, name, true, currentActive);
            }
        }
    }

    adjustScrollDisplays() {
        if (!this.previewElements?.scrollDisplays) return;
        this.lastScrollDirection = null;
        this.currentScrollCount = 0;

        for (const display of this.previewElements.scrollDisplays) {
            const arrow = display.querySelector(".scroll-arrow");
            const count = display.querySelector(".scroll-count");
            arrow.innerHTML = display.dataset.defaultLabel || "";
            arrow.style.transform = "none";
            count.textContent = "";
            display.classList.remove("active");

            const containerWidth = display.clientWidth - 16;
            const textWidth = this.utils.measureTextWidth(arrow);
            let scale = 1.1;
            if (textWidth * scale > containerWidth) scale = containerWidth / textWidth;
            arrow.style.transform = `scale(${scale})`;
        }
    }

    handleScroll(dir) {
        const els = this.previewElements;
        if (!dir || !els?.scrollDisplays?.length) return;

        if (this.lastScrollDirection !== null && this.lastScrollDirection !== dir) this.currentScrollCount = 0;
        this.lastScrollDirection = dir;
        this.currentScrollCount++;

        const count = this.currentScrollCount;
        const animDur = this.animDuration || "0.15s";

        for (let i = 0; i < els.scrollDisplays.length; i++) {
            const display = els.scrollDisplays[i];
            const scrollDir = display.dataset.scrollDir;
            if (scrollDir === "up" && dir > 0) continue;
            if (scrollDir === "down" && dir < 0) continue;

            const arrow = els.scrollArrows[i];
            const countEl = els.scrollCounts[i];

            if (!scrollDir) arrow.innerHTML = dir === -1 ? (display.dataset.upLabel || "↑") : (display.dataset.downLabel || "↓");

            const containerWidth = display.clientWidth - 16;
            const scale = arrow.scrollWidth > containerWidth ? containerWidth / arrow.scrollWidth : 1;
            arrow.style.transform = `scale(${scale})`;

            if (!display.classList.contains("active")) {
                if (this.analogMode) {
                    display.style.setProperty("transition", `color ${animDur} cubic-bezier(0.4,0,0.2,1), background ${animDur} cubic-bezier(0.4,0,0.2,1), border-color ${animDur} cubic-bezier(0.4,0,0.2,1), box-shadow ${animDur} cubic-bezier(0.4,0,0.2,1), transform 0.05s cubic-bezier(0.4,0,0.2,1)`, "important");
                    const pressScale = this._pressScaleFor(display);
                    const scaleY = pressScale || 1.05;
                    const scaleX = pressScale > 1 ? this._getPressScale(display, pressScale) : scaleY;
                    display.style.setProperty("transform", `scale(${scaleX}, ${scaleY})`, "important");
                }
                if (display.dataset.moveToTop === "1") display.style.zIndex = String(++this._moveToTopZCounter);
            }
            display.classList.add("active");

            requestAnimationFrame(() => {
                countEl.textContent = count + "x";
                countEl.classList.remove("animate", "scroll-up", "scroll-down");
                countEl.classList.add(dir === -1 ? "scroll-up" : "scroll-down");
                void countEl.offsetWidth;
                countEl.classList.add("animate");
            });
        }

        clearTimeout(this.scrollTimeout);
        this.scrollTimeout = setTimeout(() => {
            this.adjustScrollDisplays();
            for (const display of els.scrollDisplays) {
                display.classList.remove("active");
                if (this.analogMode) display.style.setProperty("transform", "scale(1)", "important");
                if (display.dataset.moveToTop === "1") display.style.zIndex = display.dataset.baseZIndex;
            }
        }, this.scrollHoldMs || 250);
    }

    adjustKeyFontSizes(unpressedBorderWidth = 0) {
        for (const key of document.querySelectorAll(".key")) {
            key.style.fontSize = "";
            const labelEl = key.querySelector(".key-label-primary") || key;
            const textWidth = this.utils.measureTextWidth(labelEl);
            const keyWidth = parseFloat(window.getComputedStyle(key).getPropertyValue("--key-width")) || 50;
            const containerWidth = keyWidth - (unpressedBorderWidth * 2);
            if (textWidth > containerWidth) this.utils.scaleKeyFontSize(key, containerWidth, textWidth);
        }
    }

    setAnalogDepthTarget(keyName, depth) {
        if (!this.analogMode && this._cachedOpts) {
            this.analogMode = true;
            this.applyStyles(this._cachedOpts);
        }
        this.analogTargetDepths[keyName] = depth;
        if (this.analogCurrentDepths[keyName] === undefined) this.analogCurrentDepths[keyName] = 0;
        if (!this.analogRafId) {
            this._analogLastTime = 0;
            this.analogRafId = requestAnimationFrame(this._analogRafLoop);
        }
    }

    _analogRafLoop(now) {
        const dt = this._analogLastTime ? Math.min(now - this._analogLastTime, 100) : 16.67;
        this._analogLastTime = now;

        this.analogRafId = null;
        if (!this.previewElements) return;

        const SNAP = 0.001;
        let anyActive = false;

        for (const keyName of Object.keys(this.analogTargetDepths)) {
            const target = this.analogTargetDepths[keyName];
            let current = this.analogCurrentDepths[keyName] ?? 0;

            if (!this.analogSmoothing) {
                current = target;
            } else {
                const delta = target - current;
                if (Math.abs(delta) < SNAP) {
                    current = target;
                } else {
                    const lerp = delta < 0 ? 0.7 : 0.35;
                    const alpha = 1 - Math.pow(1 - lerp, dt / 16.667);
                    current += delta * alpha;
                    anyActive = true;
                }
            }
            this.analogCurrentDepths[keyName] = current;
            this._renderAnalogDepth(keyName, current);

            if (current === 0 && target === 0) {
                delete this.analogTargetDepths[keyName];
                delete this.analogCurrentDepths[keyName];
            }
        }

        if (anyActive || Object.keys(this.analogTargetDepths).length > 0)
            this.analogRafId = requestAnimationFrame(this._analogRafLoop);
    }

    _renderAnalogDepth(keyName, depth) {
        if (!this.previewElements) return;
        const elements = this.previewElements.keyElements.get(keyName) || this.previewElements.gamepadElements?.get(keyName);
        if (!elements?.length) return;

        const depthThreshold = 0.01;
        const effectiveDepth = depth < depthThreshold ? 0 : depth;

        const unpressedWidth = this.outlineScaleUnpressed ?? 2;
        const pressedWidth = this.outlineScalePressed ?? 2;
        const keyLegendMode = this.keyLegendMode || "inverting";

        const showFill = this.analogDisplayMode !== "percent";
        const showPercent = this.analogDisplayMode === "percent" || this.analogDisplayMode === "both";

        for (const el of elements) {
            if (showFill) {
                if (effectiveDepth > 0) el.classList.add("analog-key");
                else if (!el.classList.contains("active")) el.classList.remove("analog-key");

                const pressScale = this._pressScaleFor(el);
                const maxScaleY = pressScale || 1.05;
                const maxScaleX = pressScale > 1 ? this._getPressScale(el, pressScale) : maxScaleY;
                const scaleX = 1 + (maxScaleX - 1) * effectiveDepth;
                const scaleY = 1 + (maxScaleY - 1) * effectiveDepth;
                el.style.setProperty("transform", `scale(${scaleX}, ${scaleY})`, "important");

                const radius = this.borderRadius + (this.pressedRadius - this.borderRadius) * effectiveDepth;
                el.style.setProperty("border-radius", `${radius.toFixed(2)}px`, "important");

                const fillHeight = effectiveDepth * 100;
                const borderWidth = unpressedWidth + (pressedWidth - unpressedWidth) * effectiveDepth;
                el.style.setProperty("border-width", `${borderWidth}px`, "important");

                if (effectiveDepth > 0) {
                    const pct = fillHeight.toFixed(1);
                    el.style.setProperty("background-image",
                        `linear-gradient(to top, ${this.activeBgColor} ${pct}%, transparent ${pct}%)`,
                        "important");
                } else {
                    el.style.removeProperty("background-image");
                }
                if (!el.classList.contains("scroll-display")) {
                    el.style.removeProperty("border-color");
                    el.style.removeProperty("box-shadow");
                }
            } else {
                el.classList.remove("analog-key");
                el.style.removeProperty("transform");
                el.style.removeProperty("border-radius");
                el.style.removeProperty("border-width");
                el.style.removeProperty("background-image");
            }

            if (showPercent) {
                let pctEl = el.querySelector(".analog-depth-pct");
                if (!pctEl) {
                    pctEl = document.createElement("span");
                    pctEl.className = "analog-depth-pct";
                    el.appendChild(pctEl);
                }
                if (effectiveDepth > 0) {
                    pctEl.textContent = `${Math.round(effectiveDepth * 100)}%`;
                    pctEl.classList.add("visible");
                } else {
                    pctEl.classList.remove("visible");
                }
            } else {
                el.querySelector(".analog-depth-pct")?.remove();
            }

            const primary = el.querySelector(".key-label-primary");
            const inverted = el.querySelector(".key-label-inverted");

            if (keyLegendMode === "fading") {
                if (primary) primary.style.color = this.utils.lerpColor(this.inactiveColor, this.fontColor, Math.min(1, depth));
                if (inverted) inverted.style.clipPath = "inset(100% 0 0 0)";
            } else if (keyLegendMode === "inverting") {
                if (primary) primary.style.setProperty("color", this.inactiveColor, "important");
                if (inverted) inverted.style.clipPath = `inset(${((1 - effectiveDepth) * 100).toFixed(2)}% 0 0 0)`;
            } else {
                if (primary) primary.style.removeProperty("color");
                if (inverted) inverted.style.clipPath = "inset(100% 0 0 0)";
            }
        }
    }

    _resizeMousePad() {
        if (!this.mousePadCanvas) return;
        const wrap = this.mousePadCanvas.parentElement;
        if (!wrap) return;
        const logicalW = parseFloat(wrap.style.width) || wrap.offsetWidth;
        const logicalH = parseFloat(wrap.style.height) || wrap.offsetHeight;
        if (!logicalW || !logicalH) return;
        const dpr = (window.devicePixelRatio || 1) * 3;
        this.mousePadCanvas.width = Math.round(logicalW * dpr);
        this.mousePadCanvas.height = Math.round(logicalH * dpr);
        this.mousePadCanvas.style.width = `${logicalW}px`;
        this.mousePadCanvas.style.height = `${logicalH}px`;
        this.mousePadCanvas.dataset.logicalW = logicalW;
        this.mousePadCanvas.dataset.logicalH = logicalH;
        this.mousePadCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
        this.mousePadCursorX = logicalW / 2;
        this.mousePadCursorY = logicalH / 2;
        this.mousePadTrail = [];
    }

    handleMouseMove(dx, dy) {
        if (!this.mousePadCanvas || !this.mousePadCtx) return;
        const W = parseFloat(this.mousePadCanvas.dataset.logicalW) || 0;
        const H = parseFloat(this.mousePadCanvas.dataset.logicalH) || 0;
        if (!W || !H) return;

        if (this.mousePadCursorX === null) {
            this.mousePadCursorX = W / 2;
            this.mousePadCursorY = H / 2;
            return;
        }

        const scale = Math.sqrt((W * H) / (300 * 200));
        const scaleX = scale;
        const scaleY = scale;
        const BASE_SENSITIVITY = 0.05 * this.MOUSEPAD_SENSITIVITY;
        const now = performance.now();
        const m1Active = this.MOUSEPAD_M1_HIGHLIGHT && this.activeMouseButtons.has("mouse_left");
        const HARD_CAP = 5000;

        if (this.MOUSEPAD_MODE === "pan") {
            if (this.MOUSEPAD_PAN_X === undefined) { this.MOUSEPAD_PAN_X = 0; this.MOUSEPAD_PAN_Y = 0; }
            const movX = dx * BASE_SENSITIVITY * scaleX;
            const movY = dy * BASE_SENSITIVITY * scaleY;
            this.MOUSEPAD_PAN_X -= movX;
            this.MOUSEPAD_PAN_Y -= movY;
            const segLen = Math.sqrt(movX * movX + movY * movY);
            if (this.MOUSEPAD_SHOW_DISTANCE) this._mousePadTotalDistancePx += Math.sqrt(dx * dx + dy * dy);
            const prevDist = this.mousePadTrail.length > 0 ? (this.mousePadTrail[this.mousePadTrail.length - 1].d || 0) : 0;
            this.mousePadTrail.push({ dx: movX, dy: movY, t: now, m1: m1Active, d: prevDist + segLen });
            const maxDist = this.MOUSEPAD_TRAIL_LENGTH || 150;
            while (this.mousePadTrail.length > 1) {
                const tipDist = this.mousePadTrail[this.mousePadTrail.length - 1].d;
                if (tipDist - this.mousePadTrail[0].d > maxDist) this.mousePadTrail.shift();
                else break;
            }
            if (this.mousePadTrail.length > HARD_CAP) this.mousePadTrail.shift();
        } else {
            const prevX = this.mousePadCursorX, prevY = this.mousePadCursorY;
            this.mousePadCursorX = ((this.mousePadCursorX + dx * BASE_SENSITIVITY * scaleX) % W + W) % W;
            this.mousePadCursorY = ((this.mousePadCursorY + dy * BASE_SENSITIVITY * scaleY) % H + H) % H;

            const wrapped = Math.abs(this.mousePadCursorX - prevX) > W / 2 || Math.abs(this.mousePadCursorY - prevY) > H / 2;
            if (wrapped) this.mousePadTrail.push(null);
            if (this.MOUSEPAD_SHOW_DISTANCE) this._mousePadTotalDistancePx += Math.sqrt(dx * dx + dy * dy);

            const segLen = wrapped ? 0 : Math.sqrt(
                (this.mousePadCursorX - prevX) ** 2 + (this.mousePadCursorY - prevY) ** 2
            );
            let prevDist = 0;
            for (let i = this.mousePadTrail.length - 1; i >= 0; i--) {
                if (this.mousePadTrail[i] !== null) { prevDist = this.mousePadTrail[i].d || 0; break; }
            }
            this.mousePadTrail.push({ x: this.mousePadCursorX, y: this.mousePadCursorY, t: now, m1: m1Active, d: prevDist + segLen });
            const maxDist = this.MOUSEPAD_TRAIL_LENGTH || 150;
            const tip = this.mousePadTrail[this.mousePadTrail.length - 1];
            const tipD = tip ? tip.d : 0;
            while (this.mousePadTrail.length > 1) {
                const first = this.mousePadTrail[0];
                const firstD = first === null ? (this.mousePadTrail[1]?.d ?? tipD) : first.d;
                if (tipD - firstD > maxDist) this.mousePadTrail.shift();
                else break;
            }
            if (this.mousePadTrail.length > HARD_CAP) this.mousePadTrail.shift();
        }

        if (!this.mousePadRafId) this.mousePadRafId = requestAnimationFrame(this._mousePadRafLoop);
    }

    async _mousePadLoadGif(url) {
        try {
            const resp = await fetch(url);
            const buf = await resp.arrayBuffer();
            if (url !== this.MOUSEPAD_BG_TEXTURE) return;
            const decoder = new ImageDecoder({ data: buf, type: "image/gif" });
            await decoder.tracks.ready;
            if (url !== this.MOUSEPAD_BG_TEXTURE) { decoder.close?.(); return; }

            this._mousePadGifDecoder = decoder;
            this._mousePadGifFrameCount = decoder.tracks.selectedTrack.frameCount;
            this._mousePadGifFrameIndex = 0;
            this._mousePadTextureAnimated = this._mousePadGifFrameCount > 1;
            this._mousePadGifAdvance(decoder);
            if (!this.mousePadRafId && this.mousePadCtx)
                this.mousePadRafId = requestAnimationFrame(this._mousePadRafLoop);
        } catch (e) {
            console.warn(`mouse_pad: failed to decode gif texture: ${e}`);
        }
    }

    _mousePadGifAdvance(decoder) {
        decoder.decode({ frameIndex: this._mousePadGifFrameIndex }).then((result) => {
            if (this._mousePadGifDecoder !== decoder) { result.image.close(); return; }
            this._mousePadGifFrame?.close();
            this._mousePadGifFrame = result.image;
            const delayMs = Math.max(20, (result.image.duration || 100000) / 1000);
            this._mousePadGifFrameIndex = (this._mousePadGifFrameIndex + 1) % this._mousePadGifFrameCount;
            if (this._mousePadGifFrameCount > 1)
                this._mousePadGifTimer = setTimeout(() => this._mousePadGifAdvance(decoder), delayMs);
        }).catch(() => {});
    }

    _mousePadRafLoop() {
        this.mousePadRafId = null;
        if (!this.mousePadCtx || !this.mousePadCanvas) return;

        const now = performance.now();

        const ctx = this.mousePadCtx;
        const W = parseFloat(this.mousePadCanvas.dataset.logicalW) || this.mousePadCanvas.width;
        const H = parseFloat(this.mousePadCanvas.dataset.logicalH) || this.mousePadCanvas.height;
        const maxAge = this.MOUSEPAD_TRAIL_MS;

        ctx.clearRect(0, 0, W, H);

        if (this._mousePadTextureImg || this._mousePadVideoEl || this._mousePadGifFrame || this.MOUSEPAD_MODE === "pan") {
            const [r, g, b] = this._activeColorRGB || [139, 92, 246];
            const tintColor = `rgba(${r},${g},${b},0.13)`;

            let texSrc = null;
            let tw = 0, th = 0;
            if (this._mousePadVideoEl) {
                texSrc = this._mousePadVideoEl;
                tw = this._mousePadVideoEl.videoWidth;
                th = this._mousePadVideoEl.videoHeight;
            } else if (this._mousePadGifFrame) {
                texSrc = this._mousePadGifFrame;
                tw = texSrc.displayWidth || texSrc.codedWidth;
                th = texSrc.displayHeight || texSrc.codedHeight;
            } else if (this._mousePadTextureImg) {
                texSrc = this._mousePadTextureImg;
                tw = texSrc.naturalWidth || texSrc.width;
                th = texSrc.naturalHeight || texSrc.height;
            }

            if (texSrc && tw > 0 && th > 0) {
                const zoom = this.MOUSEPAD_TEXTURE_ZOOM || 1;
                const dpr = (window.devicePixelRatio || 1) * 2;
                const neededW = Math.round(tw * zoom * dpr);
                const neededH = Math.round(th * zoom * dpr);

                const needRebuild = this._mousePadTextureAnimated ||
                    !this._mousePadTextureTintCanvas ||
                    this._mousePadTextureTintCanvas.width !== neededW ||
                    this._mousePadTextureTintCanvas.height !== neededH ||
                    this._mousePadTextureTintCanvas._tintColor !== tintColor ||
                    this._mousePadTextureTintCanvas._zoom !== zoom ||
                    this._mousePadTextureTintCanvas._dpr !== dpr;

                if (needRebuild) {
                    let tc = this._mousePadTextureTintCanvas;
                    if (!tc || tc.width !== neededW || tc.height !== neededH) {
                        tc = document.createElement("canvas");
                        tc.width = neededW;
                        tc.height = neededH;
                        this._mousePadTextureTintCanvas = tc;
                        this._mousePadTexturePattern = null;
                    }
                    const tc2d = tc.getContext("2d");
                    tc2d.globalCompositeOperation = "source-over";
                    tc2d.clearRect(0, 0, neededW, neededH);
                    tc2d.drawImage(texSrc, 0, 0, neededW, neededH);
                    tc2d.globalCompositeOperation = "multiply";
                    tc2d.fillStyle = tintColor;
                    tc2d.fillRect(0, 0, neededW, neededH);
                    tc2d.globalCompositeOperation = "destination-in";
                    tc2d.drawImage(texSrc, 0, 0, neededW, neededH);
                    tc2d.globalCompositeOperation = "source-over";
                    tc._tintColor = tintColor;
                    tc._zoom = zoom;
                    tc._dpr = dpr;
                    if (!this._mousePadTextureAnimated)
                        this._mousePadTexturePattern = ctx.createPattern(tc, "repeat");
                }

                const tc = this._mousePadTextureTintCanvas;
                const tcDpr = tc._dpr || 1;
                const tilW = tc.width / tcDpr;
                const tilH = tc.height / tcDpr;
                const panX = this.MOUSEPAD_MODE === "pan" ? (this.MOUSEPAD_PAN_X || 0) : 0;
                const panY = this.MOUSEPAD_MODE === "pan" ? (this.MOUSEPAD_PAN_Y || 0) : 0;
                const centerOffX = W / 2 - tilW / 2;
                const centerOffY = H / 2 - tilH / 2;
                const rawX = centerOffX + panX;
                const rawY = centerOffY + panY;
                const wrapX = ((rawX % tilW) + tilW) % tilW;
                const wrapY = ((rawY % tilH) + tilH) % tilH;

                const opacity = this.MOUSEPAD_TEXTURE_OPACITY ?? 1;
                if (opacity !== 1) ctx.globalAlpha = opacity;
                if (this._mousePadTextureAnimated) {
                    const startX = wrapX - tilW;
                    const startY = wrapY - tilH;
                    for (let y = startY; y < H; y += tilH)
                        for (let x = startX; x < W; x += tilW)
                            ctx.drawImage(tc, x, y, tilW, tilH);
                } else if (this._mousePadTexturePattern) {
                    const mat = new DOMMatrix().scale(1 / tcDpr).translate(wrapX * tcDpr, wrapY * tcDpr);
                    this._mousePadTexturePattern.setTransform(mat);
                    ctx.fillStyle = this._mousePadTexturePattern;
                    ctx.fillRect(0, 0, W, H);
                }
                if (opacity !== 1) ctx.globalAlpha = 1;
            } else if (this.MOUSEPAD_MODE === "pan") {
                const SZ = 12;
                const panX = ((this.MOUSEPAD_PAN_X || 0) % (SZ * 2) + SZ * 2) % (SZ * 2);
                const panY = ((this.MOUSEPAD_PAN_Y || 0) % (SZ * 2) + SZ * 2) % (SZ * 2);
                for (let row = -1; row < Math.ceil(H / SZ) + 1; row++) {
                    for (let col = -1; col < Math.ceil(W / SZ) + 1; col++) {
                        if ((row + col) % 2 === 0) continue;
                        ctx.fillStyle = tintColor;
                        ctx.fillRect(
                            Math.floor(col * SZ + panX - SZ),
                            Math.floor(row * SZ + panY - SZ),
                            SZ, SZ
                        );
                    }
                }
            }
        }
        if (this.mousePadTrail.length > 0 && maxAge > 0) {
            const cutoff = now - maxAge;
            let firstValid = 0;
            
            while (firstValid < this.mousePadTrail.length) {
                const p = this.mousePadTrail[firstValid];
                if (p !== null && p.t >= cutoff) break;
                firstValid++;
            }
            
            if (firstValid > 0) this.mousePadTrail.splice(0, firstValid);
        }

        const trail = this.mousePadTrail;
        const trailPx = this.MOUSEPAD_TRAIL_PX;
        const totalLen = trail.length;
        let lastPoint = null;
        for (let i = trail.length - 1; i >= 0; i--) { if (trail[i] !== null) { lastPoint = trail[i]; break; } }
        const noFadeout = maxAge <= 0;
        const idleFade = noFadeout ? (lastPoint ? 1 : 0) : (lastPoint ? Math.max(0, 1 - (now - lastPoint.t) / maxAge) : 0);

        ctx.save();
        const catmullRom = (p0, p1, p2, p3, t) => {
            const t2 = t * t, t3 = t2 * t;
            return {
                x: 0.5 * ((2 * p1.x) + (-p0.x + p2.x) * t + (2 * p0.x - 5 * p1.x + 4 * p2.x - p3.x) * t2 + (-p0.x + 3 * p1.x - 3 * p2.x + p3.x) * t3),
                y: 0.5 * ((2 * p1.y) + (-p0.y + p2.y) * t + (2 * p0.y - 5 * p1.y + 4 * p2.y - p3.y) * t2 + (-p0.y + 3 * p1.y - 3 * p2.y + p3.y) * t3),
            };
        };

        const STEPS = 6;
        const TAPER_PTS = 12;

        let _dbgStrokes = 0;
        const drawSmoothedRun = (pts, fade = 1, drawTipDot = true) => {
            if (pts.length < 2) return;
            const taperEnd = Math.min(pts.length - 1, TAPER_PTS);
            const strokeRange = (fromIdx, toIdx, width, color) => {
                if (toIdx <= fromIdx) return;
                _dbgStrokes++;
                ctx.beginPath();
                const start = catmullRom(pts[Math.max(0, fromIdx - 1)], pts[fromIdx], pts[Math.min(pts.length - 1, fromIdx + 1)], pts[Math.min(pts.length - 1, fromIdx + 2)], 0);
                ctx.moveTo(start.x, start.y);
                for (let i = fromIdx; i < toIdx; i++) {
                    const p0 = pts[Math.max(0, i - 1)], p1 = pts[i], p2 = pts[i + 1], p3 = pts[Math.min(pts.length - 1, i + 2)];
                    for (let s = 1; s <= STEPS; s++) { const pt = catmullRom(p0, p1, p2, p3, s / STEPS); ctx.lineTo(pt.x, pt.y); }
                }
                ctx.strokeStyle = color;
                ctx.lineWidth = width;
                ctx.lineCap = "round";
                ctx.lineJoin = "round";
                ctx.stroke();
            };
            for (let i = 0; i < taperEnd; i++) {
                const isM1 = this.MOUSEPAD_M1_HIGHLIGHT && (pts[i].m1 || pts[i + 1].m1);
                const baseWidth = trailPx * (isM1 ? 1.5 : 1);
                const color = isM1 ? this._mousePadColorBright(fade) : this._mousePadColor(fade);
                const w = baseWidth * (i + 1) / taperEnd;
                _dbgStrokes++;
                const p0 = pts[Math.max(0, i - 1)], p1 = pts[i], p2 = pts[i + 1], p3 = pts[Math.min(pts.length - 1, i + 2)];
                ctx.beginPath();
                const sp = catmullRom(p0, p1, p2, p3, 0);
                ctx.moveTo(sp.x, sp.y);
                for (let s = 1; s <= STEPS; s++) { const pt = catmullRom(p0, p1, p2, p3, s / STEPS); ctx.lineTo(pt.x, pt.y); }
                ctx.strokeStyle = color;
                ctx.lineWidth = w;
                ctx.lineCap = "round";
                ctx.lineJoin = "round";
                ctx.stroke();
            }
            if (taperEnd < pts.length - 1) {
                let groupStart = taperEnd;
                let groupM1 = this.MOUSEPAD_M1_HIGHLIGHT && pts[taperEnd].m1;
                for (let i = taperEnd + 1; i <= pts.length - 1; i++) {
                    const m1 = this.MOUSEPAD_M1_HIGHLIGHT && pts[i].m1;
                    if (m1 !== groupM1 || i === pts.length - 1) {
                        const bw = trailPx * (groupM1 ? 1.5 : 1);
                        const col = groupM1 ? this._mousePadColorBright(fade) : this._mousePadColor(fade);
                        strokeRange(groupStart, i, bw, col);
                        groupStart = i;
                        groupM1 = m1;
                    }
                }
            }
            if (drawTipDot) {
                const tip = pts[pts.length - 1];
                const tipM1 = this.MOUSEPAD_M1_HIGHLIGHT && tip.m1;
                ctx.beginPath();
                ctx.arc(tip.x, tip.y, trailPx * (tipM1 ? 1.5 : 1) * 1.2, 0, Math.PI * 2);
                ctx.fillStyle = tipM1 ? this._mousePadColorBright(fade) : this._mousePadColor(fade);
                ctx.fill();
            }
        };

        const drawTip = (tip, fade = 1) => {
            if (!tip) return;
            const tipM1 = this.MOUSEPAD_M1_HIGHLIGHT && tip.m1;
            ctx.beginPath();
            ctx.arc(tip.x, tip.y, trailPx * (tipM1 ? 1.5 : 1) * 1.2, 0, Math.PI * 2);
            ctx.fillStyle = tipM1 ? this._mousePadColorBright(fade) : this._mousePadColor(fade);
            ctx.fill();
        };

        if (this.MOUSEPAD_MODE === "pan" && totalLen > 0) {
            const pts = new Array(totalLen);
            let cx = W / 2, cy = H / 2;
            pts[totalLen - 1] = { x: cx, y: cy, m1: trail[totalLen - 1].m1, d: trail[totalLen - 1].d };
            for (let i = totalLen - 2; i >= 0; i--) {
                const fwd = trail[i + 1];
                cx -= fwd.dx; cy -= fwd.dy;
                pts[i] = { x: cx, y: cy, m1: trail[i].m1, d: trail[i].d };
            }
            if (pts.length === 1) drawTip(pts[0], idleFade);
            else drawSmoothedRun(pts, idleFade);

        } else {
            let run = [];
            for (let i = 0; i < trail.length; i++) {
                const p = trail[i];
                if (p === null) { if (run.length > 1) drawSmoothedRun(run, idleFade, false); run = []; }
                else run.push(p);
            }
            if (run.length === 1) drawTip(run[0], idleFade);
            else drawSmoothedRun(run, idleFade);
        }

        ctx.restore();
        if (this.MOUSEPAD_SHOW_DISTANCE) {
            const inchesTotal = (this._mousePadTotalDistancePx || 0) / (this.MOUSEPAD_DPI || 400);
            const cmTotal = inchesTotal * 2.54;
            let distStr;
            if (cmTotal >= 100000) distStr = (cmTotal / 100000).toFixed(2) + " km";
            else if (cmTotal >= 100) distStr = (cmTotal / 100).toFixed(2) + " m";
            else distStr = cmTotal.toFixed(1) + " cm";

            let fontFamily = "sans-serif";
            if (this._fontFamilyKey === "custom-b64-font") {
                fontFamily = '"custom-b64-font", sans-serif';
            } else if (this._fontFamilyKey) {
                const el = document.querySelector(".key");
                if (el) fontFamily = window.getComputedStyle(el).fontFamily || "sans-serif";
            }
            const fontSize = Math.max(9, Math.round(Math.min(W, H) * 0.085));
            ctx.save();
            ctx.font = `${this.fontWeight || "normal"} ${fontSize}px ${fontFamily}`;
            ctx.textAlign = "right";
            ctx.textBaseline = "bottom";
            const pad = Math.round(fontSize * 0.5);
            const [ar, ag, ab] = this._activeColorRGB || [139, 92, 246];
            ctx.fillStyle = `rgba(${ar},${ag},${ab},0.92)`;
            ctx.fillText(distStr, W - pad, H - pad * 0.55);
            ctx.restore();
        }

        if (this.mousePadTrail.length > 0 && this.mousePadTrail.every(p => p === null)) this.mousePadTrail = [];
        const trailEmpty = this.mousePadTrail.length === 0;
        const trailVisuallyLive = !trailEmpty && (noFadeout ? true : idleFade > 0);
        const hasLiveTrail = trailVisuallyLive || (this.MOUSEPAD_SHOW_DISTANCE && !trailEmpty);

        if (this.MOUSEPAD_RESET_DISTANCE_AFTER_FADE && !trailVisuallyLive) this._mousePadTotalDistancePx = 0;

        if (this._mousePadWasLiveTrail && !trailVisuallyLive) {
            this.mousePadTrail = [];
            if (this.MOUSEPAD_MODE !== "pan") {
                this.mousePadCursorX = null;
                this.mousePadCursorY = null;
            }
        }
        this._mousePadWasLiveTrail = trailVisuallyLive;

        if (hasLiveTrail || this._mousePadTextureAnimated)
            this.mousePadRafId = requestAnimationFrame(this._mousePadRafLoop);
    }

    _mousePadColor(alpha) {
        if (this._activeColorRGB) {
            const [r, g, b] = this._activeColorRGB;
            return `rgba(${r},${g},${b},${alpha.toFixed(3)})`;
        }
        const hex = (this.activeColor || "#8b5cf6").replace("#", "");
        const r = parseInt(hex.slice(0, 2), 16);
        const g = parseInt(hex.slice(2, 4), 16);
        const b = parseInt(hex.slice(4, 6), 16);
        return `rgba(${r},${g},${b},${alpha.toFixed(3)})`;
    }

    _mousePadColorBright(alpha) {
        //use active font color for trail highlight for now.. glueless i will never touch this again
        const hex = (this.fontColor || "#ffffff").replace("#", "");
        const r = parseInt(hex.slice(0, 2), 16);
        const g = parseInt(hex.slice(2, 4), 16);
        const b = parseInt(hex.slice(4, 6), 16);
        return `rgba(${r},${g},${b},${Math.min(1, alpha * 1.2).toFixed(3)})`;
    }

    _resizeInputHistory(historyId) {
        const state = this._historyCanvases[historyId];
        if (!state) return;
        const wrap = state.canvas.parentElement;
        if (!wrap) return;
        const logW = parseFloat(wrap.style.width) || wrap.offsetWidth;
        const logH = parseFloat(wrap.style.height) || wrap.offsetHeight;
        if (!logW || !logH) return;

        const dpr = window.devicePixelRatio || 1;
        state.canvas.width = Math.round(logW * dpr);
        state.canvas.height = Math.round(logH * dpr);
        state.canvas.style.width = `${logW}px`;
        state.canvas.style.height = `${logH}px`;
        state.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

        state.W = logW;
        state.H = logH;
        this._drawInputHistory(historyId);
    }

    _historyRafLoop(historyId) {
        const state = this._historyCanvases[historyId];
        if (!state) return;
        state.rafId = null;
        const stillLive = this._drawInputHistory(historyId);
        if (stillLive) state.rafId = requestAnimationFrame(this._historyRafLoops[historyId]);
    }

    _historyOverlapRanges(log, now) {
        const events = [];
        for (const e of log) {
            const end = e.end === null ? now : Math.min(e.end, now);
            if (end <= e.start) continue;
            events.push([e.start, 1]);
            events.push([end, -1]);
        }
        events.sort((a, b) => a[0] - b[0] || a[1] - b[1]);

        const ranges = [];
        let active = 0, segStart = null;
        for (const [t, delta] of events) {
            const wasOverlap = active >= 2;
            active += delta;
            const isOverlap = active >= 2;
            if (!wasOverlap && isOverlap) segStart = t;
            else if (wasOverlap && !isOverlap) { ranges.push([segStart, t]); segStart = null; }
        }
        return ranges;
    }

    _historyPerfectLinkedIndices(log, marginMs) {
        const indices = new Set();
        for (let i = 0; i < log.length - 1; i++) {
            const a = log[i], b = log[i + 1];
            if (a.key === b.key || a.end == null) continue;
            if (b.start < a.end) continue; //overlapping
            if (b.start - a.end <= marginMs) { indices.add(i); indices.add(i + 1); }
        }
        return indices;
    }

    _drawInputHistory(historyId) {
        const state = this._historyCanvases[historyId];
        if (!state?.ctx) return false;
        const {
            ctx, W, H, vertical, reverseDirection, scrollSpeed, trackedKeys, highlightOverlap,
            perfectGapMs, barColor, overlapColor, perfectColor,
        } = state;

        ctx.clearRect(0, 0, W, H);
        if (!trackedKeys.length) return false;

        const now = performance.now();
        const pxPerMs = scrollSpeed / 1000;
        const scrollAxisSize = vertical ? H : W;
        const crossAxisSize = vertical ? W : H;
        const laneSize = crossAxisSize / trackedKeys.length;

        const barThickness = Math.max(1, laneSize - 1);
        const laneInset = (laneSize - barThickness) / 2;

        const agoPx = (t) => Math.max(0, now - t) * pxPerMs;
        const posOf = (t) => reverseDirection ? scrollAxisSize - agoPx(t) : agoPx(t);
        const barRange = (entry) => {
            const p0 = posOf(entry.start), p1 = posOf(entry.end ?? now);
            return [Math.min(p0, p1), Math.max(1, Math.abs(p1 - p0))];
        };

        state.log = state.log.filter(e => agoPx(e.end ?? now) <= scrollAxisSize);

        const outlineRgba = this.utils.hexToRgba(this.outlineColor || "#4f4f4f", 0.5);
        for (let i = 1; i < trackedKeys.length; i++) {
            const p = i * laneSize;
            ctx.fillStyle = outlineRgba;
            if (vertical) ctx.fillRect(p - 0.5, 0, 1, H);
            else ctx.fillRect(0, p - 0.5, W, 1);
        }

        const perfectIndices = perfectGapMs > 0 ? this._historyPerfectLinkedIndices(state.log, perfectGapMs) : null;
        const barRgba = this.utils.hexToRgba(barColor || "#8b5cf6", 0.9);
        const perfectRgba = this.utils.hexToRgba(perfectColor || "#8b5cf6", 0.9);
        let anyOpen = false;

        trackedKeys.forEach((keyName, i) => {
            const laneStart = i * laneSize + laneInset;
            state.log.forEach((entry, logIdx) => {
                if (entry.key !== keyName) return;
                if (entry.end === null) anyOpen = true;
                const [barStart, barLen] = barRange(entry);
                ctx.fillStyle = perfectIndices?.has(logIdx) ? perfectRgba : barRgba;
                if (vertical) ctx.fillRect(laneStart, barStart, barThickness, barLen);
                else ctx.fillRect(barStart, laneStart, barLen, barThickness);
            });
        });

        if (highlightOverlap) {
            const ranges = this._historyOverlapRanges(state.log, now);
            
            if (ranges.length) {
                ctx.fillStyle = this.utils.hexToRgba(overlapColor || "#ffffff", 1);
                trackedKeys.forEach((keyName, i) => {
                    const laneStart = i * laneSize + laneInset;
                    
                    for (const entry of state.log) {
                        if (entry.key !== keyName) continue;
                        const entryEnd = entry.end === null ? now : Math.min(entry.end, now);
                        
                        for (const [rangeStart, rangeEnd] of ranges) {
                            const from = Math.max(entry.start, rangeStart), to = Math.min(entryEnd, rangeEnd);
                            if (to <= from) continue;
                            const [barStart, barLen] = barRange({ start: from, end: to });
                            if (vertical) ctx.fillRect(laneStart, barStart, barThickness, barLen);
                            else ctx.fillRect(barStart, laneStart, barLen, barThickness);
                        }
                    }
                });
            }
        }

        return anyOpen || state.log.length > 0;
    }

    _resizeJoystick(stickId) {
        const state = this._joystickCanvases[stickId];
        if (!state) return;
        const wrap = state.canvas.parentElement;
        if (!wrap) return;
        const logW = parseFloat(wrap.style.width) || wrap.offsetWidth;
        const logH = parseFloat(wrap.style.height) || wrap.offsetHeight;
        if (!logW || !logH) return;

        const GLOW_PAD = Math.round(Math.min(logW, logH) * 0.35);
        const totalLogW = logW + GLOW_PAD * 2;
        const totalLogH = logH + GLOW_PAD * 2;

        const dpr = (window.devicePixelRatio || 1) * 3;
        state.canvas.width = Math.round(totalLogW * dpr);
        state.canvas.height = Math.round(totalLogH * dpr);
        state.canvas.style.width = `${totalLogW}px`;
        state.canvas.style.height = `${totalLogH}px`;
        state.canvas.style.left = `-${GLOW_PAD}px`;
        state.canvas.style.top = `-${GLOW_PAD}px`;

        state.ctx.setTransform(dpr, 0, 0, dpr, GLOW_PAD * dpr, GLOW_PAD * dpr);

        state.W = logW;
        state.H = logH;
        state.glowPad = GLOW_PAD;
        state.posX = 0.5;
        state.posY = 0.5;
        this._drawJoystick(stickId);
    }

    handleJoystickMove(stickId, axisX, axisY) {
        const state = this._joystickCanvases[stickId];
        if (!state) return;

        const resolve = (value, invert) => {
            if (Math.abs(value) < state.deadzone) return 0;

            return invert ? -value : value;
        };

        const posX = (resolve(axisX, state.invertX) + 1) / 2;
        const posY = (resolve(axisY, state.invertY) + 1) / 2;

        //for smol jitter
        if (posX === state.posX && posY === state.posY) return;

        state.posX = posX;
        state.posY = posY;
        if (!state.rafId) state.rafId = requestAnimationFrame(this._joystickRafLoops[stickId]);
    }

    _joystickRafLoop(stickId) {
        const state = this._joystickCanvases[stickId];
        if (!state) return;
        state.rafId = null;
        this._drawJoystick(stickId);
    }

    _drawJoystick(stickId) {
        const state = this._joystickCanvases[stickId];
        if (!state?.ctx) return;
        const { ctx, W, H, posX, posY, glowPad = 0 } = state;

        ctx.clearRect(-glowPad, -glowPad, W + glowPad * 2, H + glowPad * 2);

        const dotR = Math.min(W, H) * 0.15;

        const deflection = Math.min(1, Math.sqrt((posX - 0.5) ** 2 + (posY - 0.5) ** 2) * 8);

        const inactiveHex = this.inactiveColor || "#808080";
        const activeHex = this.activeColor || "#8b5cf6";
        const bgHex = this.key_inactive_bg_color || "#1a1a1ad1";
        const outlineHex = this.outlineColor || "#4f4f4f";

        //joy bg
        ctx.beginPath();
        ctx.ellipse(W / 2, H / 2, W / 2, H / 2, 0, 0, Math.PI * 2);
        ctx.fillStyle = bgHex;
        ctx.fill();

        //joy ring
        const unpressedW = this.outlineScaleUnpressed ?? 2;
        const pressedW = this.outlineScalePressed ?? 2;
        const ringBorderW = unpressedW + (pressedW - unpressedW) * deflection * 0.8;
        const ringColor = deflection > 0.05
            ? this.utils.lerpColor(outlineHex, activeHex, deflection * 0.8)
            : outlineHex;
        ctx.beginPath();
        ctx.ellipse(W / 2, H / 2, W / 2 - ringBorderW / 2, H / 2 - ringBorderW / 2, 0, 0, Math.PI * 2);
        ctx.strokeStyle = ringColor;
        ctx.lineWidth = ringBorderW;
        ctx.stroke();

        //dot pos
        const margin = dotR;
        const dotX = margin + posX * (W - margin * 2);
        const dotY = margin + posY * (H - margin * 2);

        //dot color
        const dotHex = this.utils.lerpColor(inactiveHex, activeHex, deflection);
        const dotMatch = dotHex.match(/\d+/g);
        const [r, g, b] = dotMatch ? dotMatch.map(Number) : [139, 92, 246];

        //dot glow
        if (deflection > 0.02) {
            const glowR = Math.min(W, H) * 0.45;
            const grd = ctx.createRadialGradient(dotX, dotY, 0, dotX, dotY, glowR);
            grd.addColorStop(0, `rgba(${r},${g},${b},${0.55 * deflection})`);
            grd.addColorStop(1, `rgba(${r},${g},${b},0)`);
            ctx.fillStyle = grd;
            ctx.fillRect(-glowPad, -glowPad, W + glowPad * 2, H + glowPad * 2);
        }

        //dot
        ctx.beginPath();
        ctx.arc(dotX, dotY, dotR, 0, Math.PI * 2);
        ctx.fillStyle = `rgba(${r},${g},${b},0.95)`;
        ctx.fill();
    }

}