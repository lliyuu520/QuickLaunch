//! Single-instance guard, tray icon, global hotkey and window show/hide.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutEvent, ShortcutState};
use serde::{Deserialize, Serialize};
use tauri::menu::{CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

use crate::launch;
use crate::win;

pub const MAIN_WINDOW: &str = "main";
pub const MAIN_WIDTH: f64 = 600.0;
/// Height of a freshly launched window (search, clipboard, notes).
const DEFAULT_HEIGHT: f64 = 420.0;
/// The search view also draws the two-row pinned dock (≈95px) above the list.
pub const SEARCH_HEIGHT: f64 = 515.0;
/// The skills board draws two columns and needs the extra room.
const SKILLS_HEIGHT: f64 = 640.0;
static SHOW_GENERATION: AtomicU32 = AtomicU32::new(0);

const TRAY_ID: &str = "quicklaunch-tray";
const MENU_OPEN: &str = "open";
const MENU_HISTORY: &str = "view-history";
const MENU_NOTES: &str = "view-notes";
const MENU_SKILLS: &str = "view-skills";
const MENU_DEFAULT_HISTORY: &str = "default-history";
const MENU_RECORD: &str = "record";
const MENU_AUTOSTART: &str = "autostart";
const MENU_QUIT: &str = "quit";

/// Emitted whenever the clipboard history changed, with the new list.
pub const HISTORY_CHANGED_EVENT: &str = "launcher://clipboard";

struct AutostartMenu(tauri::menu::CheckMenuItem<tauri::Wry>);

pub fn set_autostart(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    let result = win::set_autostart(enabled);
    let actual = win::autostart_enabled();
    // Windows toggles the check item before notifying us. Restore it from the
    // registry even if the write failed.
    if let Some(menu) = app.try_state::<AutostartMenu>() {
        if let Err(error) = menu.0.set_checked(actual) {
            log_line(&format!("autostart menu update failed: {error}"));
        }
    }
    result.map_err(|e| format!("更新开机启动失败：{e}"))?;
    let _ = app.emit_to(MAIN_WINDOW, "launcher://autostart", actual);
    Ok(actual)
}

fn on_tray_menu(app: &AppHandle, id: &str) {
    match id {
        MENU_OPEN => {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW)
                .filter(|window| window.is_visible().unwrap_or(false))
            {
                win::force_foreground(&window);
                let _ = window.set_focus();
            } else {
                show_window(app);
            }
        }
        MENU_AUTOSTART => {
            if let Err(error) = set_autostart(app, !win::autostart_enabled()) {
                log_line(&error);
            }
        }
        MENU_QUIT => app.exit(0),
        MENU_HISTORY | MENU_NOTES | MENU_SKILLS => open_view(app, tray_mode(id)),
        MENU_RECORD => crate::commands::toggle_history_from_tray(app),
        MENU_DEFAULT_HISTORY => crate::commands::set_default_view_from_tray(app),
        _ => {}
    }
}

pub fn tray_mode(id: &str) -> ShowMode {
    match id {
        MENU_HISTORY => ShowMode::History,
        MENU_NOTES => ShowMode::Notes,
        MENU_SKILLS => ShowMode::Skills,
        _ => ShowMode::Search,
    }
}

/// Registered only when the configured hotkey is taken, so the launcher can
/// still be summoned (and the conflict reported) from a fresh install.
pub const FALLBACK_HOTKEY: &str = "Ctrl+Alt+Shift+Space";

pub struct HotkeyState {
    app: AppHandle,
    current: Mutex<Option<HotKey>>,
    /// Set when the configured hotkey could not be registered, so the UI can
    /// tell the user instead of silently failing.
    error: Mutex<Option<String>>,
    /// Backup hotkey registered only while the configured one is unavailable.
    fallback: Mutex<Option<HotKey>>,
    /// Optional hotkeys that open one view directly, keyed by slot
    /// ("history" / "notes" / "skills"). Main and backup ids are reserved so a
    /// slot can never steal them.
    directs: Mutex<HashMap<&'static str, HotKey>>,
}

impl HotkeyState {
    /// Must be called on the main thread (inside `setup`).
    pub fn new(app: &AppHandle) -> Self {
        Self {
            app: app.clone(),
            current: Mutex::new(None),
            error: Mutex::new(None),
            fallback: Mutex::new(None),
            directs: Mutex::new(HashMap::new()),
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }

    pub fn current(&self) -> Option<HotKey> {
        *self.current.lock().unwrap()
    }

    /// Registers `spec` in place of the current hotkey. The previous hotkey is
    /// only unregistered once the new one is live, so a rejected edit never
    /// leaves the app unreachable.
    pub fn apply(&self, spec: &str) -> Result<HotKey, String> {
        self.apply_with(spec, || Ok(())).map(|(key, ())| key)
    }

    /// Reserve the new key without releasing the current or fallback key
    /// until the configuration has been committed.
    pub fn apply_with<T>(
        &self,
        spec: &str,
        commit: impl FnOnce() -> Result<T, String>,
    ) -> Result<(HotKey, T), String> {
        let next = parse_hotkey(spec)?;
        let mut current = self.current.lock().unwrap();
        if Some(next) == *current {
            return commit().map(|value| (next, value));
        }
        let previous = *current;
        let mut fallback = self.fallback.lock().unwrap();
        let promoted = *fallback == Some(next);
        let registered = if promoted { Ok(()) } else { self.app.global_shortcut().register(next) };
        match registered {
            Ok(()) => {
                let saved = commit().map_err(|error| {
                    if !promoted {
                        if let Err(e) = self.app.global_shortcut().unregister(next) {
                            log_line(&format!("hotkey rollback failed: {e}"));
                        }
                    }
                    error
                })?;
                if let Some(old) = previous {
                    let _ = self.app.global_shortcut().unregister(old);
                }
                *current = Some(next);
                *self.error.lock().unwrap() = None;
                if let Some(backup) = *fallback {
                    if promoted {
                        *fallback = None;
                    } else {
                        match self.app.global_shortcut().unregister(backup) {
                            Ok(()) => *fallback = None,
                            Err(e) => log_line(&format!("fallback hotkey unregister failed: {e}")),
                        }
                    }
                }
                // The caller syncs direct keys after releasing these guards
                // and, on save, after publishing the new config.
                Ok((next, saved))
            }
            Err(e) => {
                let detail = e.to_string();
                log_line(&format!("hotkey register failed: {detail}"));
                let mut message =
                    if detail.contains("already registered") || detail.contains("AlreadyRegistered") {
                        "快捷键已被其他程序占用，请换一个组合".to_string()
                    } else {
                        format!("快捷键注册失败：{detail}")
                    };
                if let Some(old) = previous {
                    message.push_str(&format!("。仍使用原快捷键 {}", hotkey_label(&old)));
                }
                *self.error.lock().unwrap() = Some(message.clone());
                Err(message)
            }
        }
    }

    /// A second, always-on hotkey so the app stays reachable when the
    /// configured one is taken by another program.
    pub fn register_fallback(&self) {
        if self.fallback.lock().unwrap().is_some() {
            return;
        }
        let Ok(parsed) = parse_hotkey(FALLBACK_HOTKEY) else {
            return;
        };
        if self.current() == Some(parsed) {
            return;
        }
        match self.app.global_shortcut().register(parsed) {
            Ok(()) => {
                *self.fallback.lock().unwrap() = Some(parsed);
                log_line(&format!("fallback hotkey {FALLBACK_HOTKEY} registered"));
            }
            Err(e) => log_line(&format!("fallback hotkey failed: {e}")),
        }
    }

    pub fn fallback(&self) -> Option<HotKey> {
        *self.fallback.lock().unwrap()
    }

    /// Brings the direct-view hotkeys in line with the config: a new spec is
    /// registered before the old one for the same slot is dropped, so an edit
    /// that turns out to be taken leaves the previous key working. Returns a
    /// message per slot that failed.
    pub fn sync_directs(&self) -> Vec<String> {
        let wanted = self
            .app
            .try_state::<crate::config::Store>()
            .map(|store| store.snapshot().direct_hotkeys)
            .unwrap_or_default();
        let mut errors = Vec::new();
        let mut held = self.directs.lock().unwrap();
        for (slot, spec) in wanted.slots() {
            let spec = spec.trim();
            if spec.is_empty() {
                if let Some(old) = held.remove(slot) {
                    let _ = self.app.global_shortcut().unregister(old);
                }
                continue;
            }
            let parsed = match parse_hotkey(spec) {
                Ok(hotkey) => hotkey,
                Err(e) => {
                    errors.push(format!(
                        "{}快捷键无效：{e}{}",
                        direct_label(slot),
                        keep_note(&held, slot)
                    ));
                    continue;
                }
            };
            if held.get(slot) == Some(&parsed) {
                continue;
            }
            if self.reserved(slot, parsed, &held) {
                errors.push(format!(
                    "{}快捷键 {spec} 与主快捷键或其他直达键冲突{}",
                    direct_label(slot),
                    keep_note(&held, slot)
                ));
                continue;
            }
            match self.app.global_shortcut().register(parsed) {
                Ok(()) => {
                    if let Some(old) = held.insert(slot, parsed) {
                        let _ = self.app.global_shortcut().unregister(old);
                    }
                    log_line(&format!("direct hotkey {slot} '{spec}' registered"));
                }
                Err(e) => {
                    let detail = e.to_string();
                    log_line(&format!("direct hotkey {slot} '{spec}' failed: {detail}"));
                    errors.push(format!(
                        "{}快捷键 {spec} 注册失败：{detail}{}",
                        direct_label(slot),
                        keep_note(&held, slot)
                    ));
                }
            }
        }
        errors
    }

    /// True when `candidate` would collide with the main or backup hotkey, or
    /// with a direct hotkey held by another slot.
    fn reserved(
        &self,
        slot: &str,
        candidate: HotKey,
        held: &HashMap<&'static str, HotKey>,
    ) -> bool {
        if self.current() == Some(candidate) || self.fallback() == Some(candidate) {
            return true;
        }
        held.iter().any(|(other, hotkey)| *other != slot && *hotkey == candidate)
    }

    /// The slot a pressed hotkey belongs to, if it is a direct-view hotkey.
    ///
    /// Unlike the remains, this runs on the hotkey callback thread, so the lock
    /// is taken unconditionally instead of unwrapping: a poisoned lock (after a
    /// panic in another thread) must not take the hotkey handler down.
    pub fn direct_for(&self, id: u32) -> Option<&'static str> {
        let held = match self.directs.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        held.iter().find(|(_, hotkey)| hotkey.id() == id).map(|(slot, _)| *slot)
    }

    /// Unregisters the main and backup hotkeys; used when the app exits.
    pub fn release(&self) {
        if let Some(current) = self.current.lock().unwrap().take() {
            let _ = self.app.global_shortcut().unregister(current);
        }
        if let Some(fallback) = self.fallback.lock().unwrap().take() {
            let _ = self.app.global_shortcut().unregister(fallback);
        }
        for (_, hotkey) in self.directs.lock().unwrap().drain() {
            let _ = self.app.global_shortcut().unregister(hotkey);
        }
    }
}

/// Global hotkey callback, wired through the plugin builder.
pub fn on_hotkey_event(app: &AppHandle, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let Some(state) = app.try_state::<std::sync::Arc<HotkeyState>>() else {
        return;
    };
    // When the configured hotkey is unavailable the tray fallback hotkey keeps
    // the app reachable.
    let matches = |hotkey: Option<HotKey>| hotkey.map(|h| h.id() == event.id).unwrap_or(false);
    if matches(state.current()) {
        toggle_window(app);
    } else if matches(state.fallback()) {
        toggle_window(app);
        let _ = app.emit_to(
            MAIN_WINDOW,
            "launcher://hotkey-warning",
            state.last_error().unwrap_or_default(),
        );
    } else if let Some(slot) = state.direct_for(event.id) {
        open_view(app, direct_mode(slot));
    }
}

/// Shows the window if hidden and switches it to `mode`, so a direct hotkey
/// behaves like the tray entry for the same view.
fn open_view(app: &AppHandle, mode: ShowMode) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || open_view_on_main(&handle, mode));
}

fn open_view_on_main(app: &AppHandle, mode: ShowMode) {
    let open = app
        .get_webview_window(MAIN_WINDOW)
        .filter(|window| window.is_visible().unwrap_or(false));
    match open {
        Some(window) => {
            win::force_foreground(&window);
            let _ = window.set_focus();
            let event = match mode {
                ShowMode::History => "launcher://open-history",
                ShowMode::Notes => "launcher://open-notes",
                ShowMode::Skills => "launcher://open-skills",
                ShowMode::Search => return,
            };
            let _ = app.emit_to(MAIN_WINDOW, event, ());
        }
        None => show_window_with(app, Some(mode)),
    }
}

/// Suffix for a failed direct-hotkey message: names the key that still works.
fn keep_note(held: &HashMap<&'static str, HotKey>, slot: &str) -> String {
    match held.get(slot) {
        Some(hotkey) => format!("，仍使用原快捷键 {}", hotkey_label(hotkey)),
        None => "，该直达键未启用".to_string(),
    }
}

fn direct_mode(slot: &str) -> ShowMode {
    match slot {
        "history" => ShowMode::History,
        "notes" => ShowMode::Notes,
        _ => ShowMode::Skills,
    }
}

pub(crate) fn direct_label(slot: &str) -> &'static str {
    match slot {
        "history" => "剪贴板",
        "notes" => "便签",
        _ => "Skills",
    }
}

/// Renders a hotkey back into the `Ctrl+Alt+Space` form used in the config.
pub fn hotkey_label(hotkey: &HotKey) -> String {
    let mut parts = Vec::new();
    if hotkey.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_string());
    }
    if hotkey.mods.contains(Modifiers::ALT) {
        parts.push("Alt".to_string());
    }
    if hotkey.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_string());
    }
    if hotkey.mods.contains(Modifiers::SUPER) {
        parts.push("Win".to_string());
    }
    parts.push(format!("{:?}", hotkey.key));
    parts.join("+")
}

/// Parses `Ctrl+Alt+Space` style accelerators. Modifiers may appear in any
/// order, the main key must come last.
pub fn parse_hotkey(spec: &str) -> Result<HotKey, String> {
    let mut mods = Modifiers::empty();
    let mut key: Option<Code> = None;
    let tokens: Vec<&str> = spec.split('+').map(str::trim).collect();
    if tokens.len() < 2 {
        return Err("快捷键需要至少一个修饰键加一个主键".into());
    }
    for (index, token) in tokens.iter().enumerate() {
        if token.is_empty() {
            return Err(format!("快捷键格式不正确：{spec}"));
        }
        let upper = token.to_ascii_uppercase();
        let modifier = match upper.as_str() {
            "CTRL" | "CONTROL" => Some(Modifiers::CONTROL),
            "ALT" | "OPTION" => Some(Modifiers::ALT),
            "SHIFT" => Some(Modifiers::SHIFT),
            "WIN" | "SUPER" | "META" | "CMD" => Some(Modifiers::SUPER),
            _ => None,
        };
        if let Some(m) = modifier {
            if key.is_some() || index + 1 == tokens.len() {
                return Err(format!("快捷键格式不正确：{spec}"));
            }
            mods |= m;
        } else if key.is_some() {
            return Err(format!("快捷键只能有一个主键：{spec}"));
        } else {
            key = Some(parse_code(&upper).ok_or_else(|| format!("无法识别的按键：{token}"))?);
        }
    }
    let key = key.ok_or_else(|| format!("快捷键缺少主键：{spec}"))?;
    Ok(HotKey::new(Some(mods), key))
}

fn parse_code(token: &str) -> Option<Code> {
    use Code::*;
    let code = match token {
        "SPACE" | " " => Space,
        "ENTER" | "RETURN" => Enter,
        "TAB" => Tab,
        "ESC" | "ESCAPE" => Escape,
        "BACKQUOTE" | "`" => Backquote,
        "BACKSLASH" | "\\" => Backslash,
        "BRACKETLEFT" | "[" => BracketLeft,
        "BRACKETRIGHT" | "]" => BracketRight,
        "COMMA" | "," => Comma,
        "PERIOD" | "." => Period,
        "MINUS" | "-" => Minus,
        "EQUAL" | "=" => Equal,
        "SEMICOLON" | ";" => Semicolon,
        "QUOTE" | "'" => Quote,
        "SLASH" | "/" => Slash,
        "ARROWUP" | "UP" => ArrowUp,
        "ARROWDOWN" | "DOWN" => ArrowDown,
        "ARROWLEFT" | "LEFT" => ArrowLeft,
        "ARROWRIGHT" | "RIGHT" => ArrowRight,
        "HOME" => Home,
        "END" => End,
        "PAGEUP" => PageUp,
        "PAGEDOWN" => PageDown,
        "INSERT" => Insert,
        "DELETE" => Delete,
        "BACKSPACE" => Backspace,
        other if other.len() == 1 && other.as_bytes()[0].is_ascii_digit() => {
            match other.as_bytes()[0] {
                b'0' => Digit0,
                b'1' => Digit1,
                b'2' => Digit2,
                b'3' => Digit3,
                b'4' => Digit4,
                b'5' => Digit5,
                b'6' => Digit6,
                b'7' => Digit7,
                b'8' => Digit8,
                _ => Digit9,
            }
        }
        other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphabetic() => {
            match other.as_bytes()[0] {
                b'A' => KeyA,
                b'B' => KeyB,
                b'C' => KeyC,
                b'D' => KeyD,
                b'E' => KeyE,
                b'F' => KeyF,
                b'G' => KeyG,
                b'H' => KeyH,
                b'I' => KeyI,
                b'J' => KeyJ,
                b'K' => KeyK,
                b'L' => KeyL,
                b'M' => KeyM,
                b'N' => KeyN,
                b'O' => KeyO,
                b'P' => KeyP,
                b'Q' => KeyQ,
                b'R' => KeyR,
                b'S' => KeyS,
                b'T' => KeyT,
                b'U' => KeyU,
                b'V' => KeyV,
                b'W' => KeyW,
                b'X' => KeyX,
                b'Y' => KeyY,
                _ => KeyZ,
            }
        }
        other if other.len() > 1 && other.starts_with('F') => {
            match other[1..].parse::<u8>().ok()? {
                1 => F1,
                2 => F2,
                3 => F3,
                4 => F4,
                5 => F5,
                6 => F6,
                7 => F7,
                8 => F8,
                9 => F9,
                10 => F10,
                11 => F11,
                12 => F12,
                13 => F13,
                14 => F14,
                15 => F15,
                16 => F16,
                17 => F17,
                18 => F18,
                19 => F19,
                20 => F20,
                21 => F21,
                22 => F22,
                23 => F23,
                24 => F24,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(code)
}

// ---------------------------------------------------------------------------
// Window
// ---------------------------------------------------------------------------

/// Called from the hotkey handler and the tray menu.
pub fn toggle_window(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window(MAIN_WINDOW) else { return; };
        let visible = window.is_visible().unwrap_or(false);
        let focused = window.is_focused().unwrap_or(false) || win::is_own_foreground(&window);
        if visible && focused {
            hide_window_on_main(&handle);
        } else {
            show_window_with(&handle, None);
        }
    });
}

fn show_window(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || show_window_with(&handle, None));
}

/// What the window is opened for when it was not already visible. The
/// clipboard-history manager hotkey opens the list; the plain hotkey opens
/// whatever the user chose as their default view.
fn initial_view(app: &AppHandle) -> ShowMode {
    let mut settings = app.state::<crate::config::Store>().snapshot().clipboard;
    settings.normalize();
    match settings.default_view {
        crate::clipboard::DefaultView::History if settings.enabled => ShowMode::History,
        _ => ShowMode::Search,
    }
}

fn show_window_with(app: &AppHandle, mode: Option<ShowMode>) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    // Remember where the user was before we take focus: a screenshot taken
    // shortly after is attributed to that window, and "粘贴" goes back there.
    win::remember_foreground();
    let mode = mode.unwrap_or_else(|| initial_view(app));
    let generation = SHOW_GENERATION.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let monitor = win::cursor_position()
        .and_then(|(x, y)| window.monitor_from_point(x as f64, y as f64).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    // Show first: Windows may override placement of a hidden window.
    SHOWN_AT.store(now_ms(), Ordering::SeqCst);
    let _ = window.show();
    resize_window(&window, mode, monitor.as_ref(), None);
    win::force_foreground(&window);
    let _ = window.set_focus();
    let _ = app.emit_to(MAIN_WINDOW, "launcher://shown", Shown { mode, generation });
    // Windows can activate the previous window instead of the one just shown
    // when the press came from another app; re-assert focus once activation
    // has settled.
    // Clicking a WebView2 window gives keyboard focus to the webview's child
    // window, which the host does not consider "focused". Only re-assert when
    // the OS foreground window is not one of ours.
    let handle = app.clone();
    std::thread::spawn(move || {
        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let Some(window) = handle.get_webview_window(MAIN_WINDOW) else {
                return;
            };
            if generation != SHOW_GENERATION.load(Ordering::SeqCst) || !window.is_visible().unwrap_or(false) {
                return;
            }
            if win::is_own_foreground(&window) {
                return;
            }
            win::force_foreground(&window);
            let _ = window.set_focus();
        }
    });
    log_line("window shown");
}

/// How the window was summoned; the UI picks the focused panel from it.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShowMode {
    Search,
    History,
    Notes,
    Skills,
}

impl ShowMode {
    fn height(self) -> f64 {
        match self {
            Self::Skills => SKILLS_HEIGHT,
            Self::Search => SEARCH_HEIGHT,
            _ => DEFAULT_HEIGHT,
        }
    }
}

#[derive(Clone, Serialize)]
struct Shown {
    mode: ShowMode,
    generation: u32,
}

/// Resize the current showing in place; delayed IPC from a prior showing is stale.
pub fn set_view_height(app: &AppHandle, view: ShowMode, generation: u32) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window(MAIN_WINDOW) else { return };
        if generation != SHOW_GENERATION.load(Ordering::SeqCst) || !window.is_visible().unwrap_or(false) {
            return;
        }
        let monitor = window.current_monitor().ok().flatten();
        let position = window.outer_position().ok();
        resize_window(&window, view, monitor.as_ref(), position);
    });
}

pub fn hide_window(app: &AppHandle) {
    let generation = SHOW_GENERATION.load(Ordering::SeqCst);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if generation == SHOW_GENERATION.load(Ordering::SeqCst) {
            hide_window_on_main(&handle);
        }
    });
}

fn hide_window_on_main(app: &AppHandle) {
    SHOW_GENERATION.fetch_add(1, Ordering::SeqCst);
    crate::clipboard::store().resume();
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
        // `hide()` is a no-op for this window's flag combination, so the OS
        // frame has to be hidden directly or Escape does nothing (see
        // `win::hide_native`).
        win::hide_native(&window);
    }
    let _ = app.emit_to(MAIN_WINDOW, "launcher://hidden", ());
    log_line("window hidden");
}

fn clamp_axis(position: i32, origin: i32, available: u32, length: u32) -> i32 {
    let end = (i64::from(origin) + i64::from(available.saturating_sub(length)))
        .min(i64::from(i32::MAX)) as i32;
    position.clamp(origin, end)
}

fn fit_axis(logical: f64, scale: f64, available: u32, frame: u32) -> u32 {
    ((logical * scale).round() as u32).min(available.saturating_sub(frame)).max(1)
}

/// Use the target monitor's DPI for summons and the current monitor's work
/// area for page changes. Reserve space for any non-client frame.
fn resize_window(
    window: &tauri::WebviewWindow,
    mode: ShowMode,
    monitor: Option<&tauri::Monitor>,
    position: Option<tauri::PhysicalPosition<i32>>,
) {
    let Some(monitor) = monitor else {
        let _ = window.set_size(tauri::LogicalSize::new(MAIN_WIDTH, mode.height()));
        if position.is_none() { let _ = window.center(); }
        return;
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let (frame_x, frame_y) = match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height)),
        _ => (0, 0),
    };
    let width = fit_axis(MAIN_WIDTH, scale, area.size.width, frame_x);
    let height = fit_axis(mode.height(), scale, area.size.height, frame_y);
    let outer_width = width.saturating_add(frame_x);
    let outer_height = height.saturating_add(frame_y);
    let point = position.unwrap_or_else(|| tauri::PhysicalPosition::new(
        area.position.x.saturating_add((area.size.width.saturating_sub(outer_width) / 2) as i32),
        area.position.y.saturating_add((f64::from(area.size.height) * 0.22) as i32),
    ));
    let target = tauri::PhysicalPosition::new(
        clamp_axis(point.x, area.position.x, area.size.width, outer_width),
        clamp_axis(point.y, area.position.y, area.size.height, outer_height),
    );
    // Move to the target monitor before sizing so the DPI transition cannot
    // rescale a size already calculated for that monitor.
    let _ = window.set_position(target);
    let _ = window.set_size(tauri::PhysicalSize::new(width, height));
    if let Ok(outer) = window.outer_size() {
        let final_position = tauri::PhysicalPosition::new(
            clamp_axis(target.x, area.position.x, area.size.width, outer.width),
            clamp_axis(target.y, area.position.y, area.size.height, outer.height),
        );
        let _ = window.set_position(final_position);
    }
}

// ---------------------------------------------------------------------------
// Tray
// ---------------------------------------------------------------------------

/// Tray mark colour: the light-theme blue is too pale on a light taskbar.
fn tray_accent() -> [u8; 3] {
    if win::apps_use_light_theme() {
        [0x1f, 0x6f, 0xeb]
    } else {
        [0x8a, 0xc4, 0xff]
    }
}

pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let mut clipboard = app.state::<crate::config::Store>().snapshot().clipboard;
    clipboard.normalize();
    let open = MenuItemBuilder::with_id(MENU_OPEN, "打开 QuickLaunch").build(app)?;
    let history = MenuItemBuilder::with_id(MENU_HISTORY, "剪贴板历史").build(app)?;
    let notes = MenuItemBuilder::with_id(MENU_NOTES, "快捷便签").build(app)?;
    let skills = MenuItemBuilder::with_id(MENU_SKILLS, "Skills 速查").build(app)?;
    let default_history = CheckMenuItemBuilder::with_id(MENU_DEFAULT_HISTORY, "呼出时显示剪贴板历史")
        .checked(clipboard.default_view == crate::clipboard::DefaultView::History)
        .build(app)?;
    let record = CheckMenuItemBuilder::with_id(MENU_RECORD, "记录剪贴板历史")
        .checked(clipboard.enabled && clipboard.history)
        .build(app)?;
    let autostart = CheckMenuItemBuilder::with_id(MENU_AUTOSTART, "开机启动")
        .checked(win::autostart_enabled())
        .build(app)?;
    app.manage(AutostartMenu(autostart.clone()));
    let _ = crate::commands::RECORD_MENU_ITEM.set(record.clone());
    let _ = crate::commands::DEFAULT_VIEW_ITEM.set(default_history.clone());
    let quit = MenuItemBuilder::with_id(MENU_QUIT, "退出").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open, &history, &notes, &skills])
        .separator()
        .item(&default_history)
        .item(&record)
        .separator()
        .item(&autostart)
        .separator()
        .item(&quit)
        .build()?;

    let (icon_rgba, icon_size) = launch::app_icon_rgba(32, tray_accent());
    let icon = tauri::image::Image::new_owned(icon_rgba, icon_size, icon_size);

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("QuickLaunch")
        .menu(&menu)
        .show_menu_on_left_click(false)
        // The menu also opens on right-click, where the click handler does not
        // fire, so the flag is cleared when the menu closes instead.
        .on_menu_event(|tray, event| {
            MENU_OPENED.store(false, Ordering::SeqCst);
            on_tray_menu(tray.app_handle(), event.id().as_ref());
        })
        .on_tray_icon_event(|tray, event| {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    if MENU_OPENED.swap(false, Ordering::SeqCst) {
                        return;
                    }
                    toggle_window(tray.app_handle());
                }
                TrayIconEvent::Leave { .. } => MENU_OPENED.store(false, Ordering::SeqCst),
                _ => {}
            }
        })
        .build(app)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != MAIN_WINDOW {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            // Closing the launcher hides it; quitting goes through the tray.
            api.prevent_close();
            hide_window(window.app_handle());
        }
        WindowEvent::Focused(false) => {
            let handle = window.app_handle().clone();
            let generation = SHOW_GENERATION.load(Ordering::SeqCst);
            let shown_at = SHOWN_AT.load(Ordering::SeqCst);
            // Empty-desktop click: hide now instead of after the blur poll.
            let on_desktop = desktop_foreground();
            // A click inside the window can briefly hand the foreground to the
            // WebView2 child window, the desktop or a third-party tool before
            // it lands. Hide only once the click has finished and focus is
            // genuinely somewhere else.
            std::thread::spawn(move || {
                let polls = if on_desktop { 1 } else { BLUR_POLLS };
                for _ in 0..polls {
                    std::thread::sleep(BLUR_POLL);
                    let Some(window) = handle.get_webview_window(MAIN_WINDOW) else {
                        return;
                    };
                    if !window.is_visible().unwrap_or(false) {
                        return;
                    }
                    if window.is_focused().unwrap_or(false) || win::is_own_foreground(&window) {
                        return;
                    }
                    if !should_hide_after_blur(BlurFacts {
                        visible: true,
                        focused: false,
                        own_foreground: false,
                        since_show_ms: now_ms() - shown_at,
                        mouse_down: win::mouse_button_down(),
                        interacting: *INTERACTING.lock().unwrap(),
                        panel_open: *PANEL_OPEN.lock().unwrap(),
                    }) {
                        return;
                    }
                    if on_desktop {
                        break;
                    }
                }
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || {
                    let Some(window) = app.get_webview_window(MAIN_WINDOW) else { return; };
                    if generation != SHOW_GENERATION.load(Ordering::SeqCst)
                        || !should_hide_after_blur(BlurFacts {
                            visible: window.is_visible().unwrap_or(false),
                            focused: window.is_focused().unwrap_or(false),
                            own_foreground: win::is_own_foreground(&window),
                            since_show_ms: now_ms() - shown_at,
                            mouse_down: win::mouse_button_down(),
                            interacting: *INTERACTING.lock().unwrap(),
                            panel_open: *PANEL_OPEN.lock().unwrap(),
                        })
                    { return; }
                    log_line(&format!("hide (foreground={})", win::foreground_title()));
                    hide_window_on_main(&app);
                });
            });
        }
        _ => {}
    }
}

/// Set while the settings or editor panel is open: losing focus must not throw
/// away unsaved input then.
static PANEL_OPEN: Mutex<bool> = Mutex::new(false);

/// Set while a click that started inside the window is being handled.
static INTERACTING: Mutex<bool> = Mutex::new(false);

/// How long after showing a blur is treated as an activation artefact. Short
/// enough that "open, then click another app" still hides, long enough that
/// Windows' initial activation hand-off does not close the window.
const SHOW_GRACE_MS: i64 = 400;

/// A real app switch keeps another window in front; a click inside the
/// launcher usually hands the foreground to a helper window and back. The
/// hide decision therefore watches the foreground for a moment and only hides
/// when it stays with a third-party window the whole time.
///
/// A click on bare desktop gives the foreground to Explorer's "Program
/// Manager" window, which is another process, so it used to count as a real
/// switch and only hid after this delay. That window is the desktop itself;
/// it hides right away (see `desktop_foreground`).
const BLUR_POLL: std::time::Duration = std::time::Duration::from_millis(80);
const BLUR_POLLS: u32 = 3;

/// Windows Explorer's class for the desktop window.
const DESKTOP_CLASS: &str = "Progman";

/// The foreground window is the desktop, i.e. a click on empty space. The
/// desktop window may sit below the taskbar in Z-order, so it is matched by
/// class rather than by comparing it with the shell window.
fn desktop_foreground() -> bool {
    win::foreground_class() == DESKTOP_CLASS
}

/// Everything the hide decision depends on, kept separate so it can be tested.
struct BlurFacts {
    visible: bool,
    focused: bool,
    own_foreground: bool,
    /// Milliseconds since the window was last shown.
    since_show_ms: i64,
    /// A mouse button was down somewhere on the system at decision time.
    mouse_down: bool,
    /// The frontend reported a click that started inside the window.
    interacting: bool,
    panel_open: bool,
}

fn should_hide_after_blur(facts: BlurFacts) -> bool {
    facts.visible
        && !facts.focused
        && !facts.own_foreground
        && !facts.mouse_down
        && !facts.interacting
        && !facts.panel_open
        && facts.since_show_ms >= SHOW_GRACE_MS
}

/// Set while a tray menu item is being handled; the click that opened the menu
/// must not toggle the window again right after.
static MENU_OPENED: AtomicBool = AtomicBool::new(false);

/// Unix ms of the last show, used to ignore spurious blurs during activation.
static SHOWN_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub fn set_panel_open(open: bool) {
    *PANEL_OPEN.lock().unwrap() = open;
}

pub fn set_interacting(active: bool) {
    *INTERACTING.lock().unwrap() = active;
}

pub fn log_line(message: &str) {
    let line = format!("[{}] {message}\n", now_ms());
    if let Some(dir) = crate::LOG_DIR.get() {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn skills_window_fits_high_dpi_and_oversized_axes_do_not_panic() {
        assert_eq!(fit_axis(ShowMode::Skills.height(), 1.25, 728, 8), 720);
        assert_eq!(fit_axis(MAIN_WIDTH, 1.75, 600, 8), 592);
        assert_eq!(clamp_axis(100, -700, 600, 800), -700);
        assert_eq!(clamp_axis(-150, -700, 600, 200), -300);
        assert_eq!(clamp_axis(-580, -700, 600, 200), -580);
    }

    use super::*;

    fn blur_facts() -> BlurFacts {
        BlurFacts {
            visible: true,
            focused: false,
            own_foreground: false,
            since_show_ms: 9_000,
            mouse_down: false,
            interacting: false,
            panel_open: false,
        }
    }

    #[test]
    fn hides_when_focus_moves_to_another_app() {
        assert!(should_hide_after_blur(blur_facts()));
    }

    #[test]
    fn keeps_window_while_a_mouse_button_is_down() {
        assert!(!should_hide_after_blur(BlurFacts {
            mouse_down: true,
            ..blur_facts()
        }));
    }

    #[test]
    fn keeps_window_while_a_click_is_being_handled() {
        assert!(!should_hide_after_blur(BlurFacts {
            interacting: true,
            ..blur_facts()
        }));
    }

    #[test]
    fn keeps_window_when_an_own_window_has_foreground() {
        // e.g. the WebView2 child window owns the foreground after a click.
        assert!(!should_hide_after_blur(BlurFacts {
            own_foreground: true,
            ..blur_facts()
        }));
    }

    #[test]
    fn keeps_window_right_after_showing_and_with_panels_open() {
        assert!(!should_hide_after_blur(BlurFacts {
            since_show_ms: 200,
            ..blur_facts()
        }));
        // Once past the grace period, a stable switch to another app hides.
        assert!(should_hide_after_blur(BlurFacts {
            since_show_ms: 5_000,
            ..blur_facts()
        }));
        assert!(!should_hide_after_blur(BlurFacts {
            panel_open: true,
            ..blur_facts()
        }));
        assert!(!should_hide_after_blur(BlurFacts {
            focused: true,
            ..blur_facts()
        }));
        assert!(!should_hide_after_blur(BlurFacts {
            visible: false,
            ..blur_facts()
        }));
    }

    #[test]
    fn parses_default_hotkey() {
        let hotkey = parse_hotkey("Ctrl+Alt+Space").unwrap();
        assert_eq!(hotkey.mods, Modifiers::CONTROL | Modifiers::ALT);
        assert_eq!(hotkey.key, Code::Space);
    }

    #[test]
    fn modifier_order_is_flexible() {
        assert!(parse_hotkey("Alt+Ctrl+Space").is_ok());
        assert!(parse_hotkey("shift+win+k").is_ok());
    }

    #[test]
    fn rejects_malformed_hotkeys() {
        assert!(parse_hotkey("Space").is_err());
        assert!(parse_hotkey("Ctrl+").is_err());
        assert!(parse_hotkey("Ctrl+Alt").is_err());
        assert!(parse_hotkey("Ctrl+A+B").is_err());
        assert!(parse_hotkey("Ctrl+Alt+NotAKey").is_err());
    }
}
