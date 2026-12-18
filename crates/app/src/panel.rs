//! Panel de configuración dibujado con Direct2D.
//!
//! Se abre con clic en el ícono de la bandeja y aplica los cambios en
//! caliente: cada edición actualiza el motor y guarda el `.ini`.

use std::cell::Cell;
use std::mem::size_of;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{ID2D1RenderTarget, ID2D1SolidColorBrush};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetDC, GetMonitorInfoW, HBRUSH,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW,
    HICON, HTCAPTION, IDC_ARROW, IDC_HAND, LoadCursorW, PostMessageW, RegisterClassW, SW_HIDE,
    SW_SHOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    ULW_ALPHA, UpdateLayeredWindow, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_SETCURSOR, WNDCLASS_STYLES, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

use crate::app::{
    PANEL_APPLY, PANEL_CLOSED, PANEL_EXIT, PANEL_LONG, PANEL_PAUSE, PANEL_SHORT, PANEL_TIPS,
    WM_PANEL_EVENT,
};
use crate::autostart;
use crate::log;
use crate::settings::{Corner, Settings};
use crate::tips::Tips;
use crate::ui;

// Geometría en DIPs.
const PANEL_W: f32 = 560.0;
const PANEL_H: f32 = 720.0;
const PAD: f32 = 24.0;
const INNER: f32 = PANEL_W - PAD * 2.0;
const RADIUS: f32 = 10.0;
const TITLE_H: f32 = 40.0;
const STATUS_Y: f32 = 54.0;
const ACTION_H: f32 = 32.0;
const TABS_Y: f32 = 134.0;
const CONTENT_Y: f32 = 186.0;
const FOOTER_H: f32 = 52.0;
const FOOTER_Y: f32 = PANEL_H - FOOTER_H;
const FIELD_W: f32 = 76.0;
const FIELD_H: f32 = 30.0;
const FIELD_X: f32 = PANEL_W - PAD - FIELD_W - 42.0;
const SWITCH_W: f32 = 40.0;
const SWITCH_H: f32 = 22.0;
const COMBO_W: f32 = 200.0;
const COMBO_X: f32 = PANEL_W - PAD - COMBO_W;
const SLIDER_W: f32 = PANEL_W - PAD - 70.0 - PAD;
const LIST_TOP: f32 = 232.0;
const TIP_ROW_H: f32 = 38.0;
const VISIBLE_TIPS: usize = 8;

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Tiempos,
    Tips,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    ShortEvery,
    ShortDuration,
    LongEvery,
    LongDuration,
    Intermediate,
    IdleShort,
    IdleLong,
    Postpone,
}

impl Field {
    fn value(self, settings: &Settings) -> u32 {
        match self {
            Self::ShortEvery => settings.short_every.as_secs() as u32 / 60,
            Self::ShortDuration => settings.short_duration.as_secs() as u32,
            Self::LongEvery => settings.long_every.as_secs() as u32 / 60,
            Self::LongDuration => settings.long_duration.as_secs() as u32 / 60,
            Self::Intermediate => settings.intermediate_duration.as_secs() as u32 / 60,
            Self::IdleShort => settings.idle_short.as_secs() as u32 / 60,
            Self::IdleLong => settings.idle_long.as_secs() as u32 / 60,
            Self::Postpone => settings.postpone_for.as_secs() as u32 / 60,
        }
    }

    fn set(self, settings: &mut Settings, value: u32) {
        let value = value.clamp(self.min(), self.max());
        let seconds = if self.unit() == "seg" {
            u64::from(value)
        } else {
            u64::from(value) * 60
        };
        let duration = Duration::from_secs(seconds);
        match self {
            Self::ShortEvery => settings.short_every = duration,
            Self::ShortDuration => settings.short_duration = duration,
            Self::LongEvery => settings.long_every = duration,
            Self::LongDuration => settings.long_duration = duration,
            Self::Intermediate => settings.intermediate_duration = duration,
            Self::IdleShort => settings.idle_short = duration,
            Self::IdleLong => settings.idle_long = duration,
            Self::Postpone => settings.postpone_for = duration,
        }
    }

    fn min(self) -> u32 {
        match self {
            Self::ShortEvery => 1,
            Self::ShortDuration => 5,
            Self::LongEvery => 10,
            Self::LongDuration => 1,
            Self::Intermediate => 1,
            Self::IdleShort => 1,
            Self::IdleLong => 2,
            Self::Postpone => 1,
        }
    }

    fn max(self) -> u32 {
        match self {
            Self::ShortEvery => 180,
            Self::ShortDuration => 600,
            Self::LongEvery => 480,
            Self::LongDuration => 60,
            Self::Intermediate => 30,
            Self::IdleShort => 60,
            Self::IdleLong => 120,
            Self::Postpone => 60,
        }
    }

    fn unit(self) -> &'static str {
        if self == Self::ShortDuration {
            "seg"
        } else {
            "min"
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Field(Field),
    TipInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slider {
    Volume,
    Opacity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Minimize,
    Close,
    Exit,
    FooterClose,
    Tab(Tab),
    Pause,
    TakeShort,
    TakeLong,
    ToggleSound,
    ToggleAlert,
    ToggleAutostart,
    Volume,
    Opacity,
    Corner,
    CornerOption(usize),
    DismissCorner,
    Field(Field),
    TipRemove(usize),
    TipInput,
    TipAdd,
    TipRestore,
}

/// Ventana de configuración.
pub struct Panel {
    hwnd: HWND,
    owner: HWND,
    settings: Settings,
    tips: Tips,
    tab: Tab,
    corner_open: bool,
    focus: Option<Focus>,
    editing: String,
    replace_on_type: bool,
    dragging: Option<Slider>,
    pressed: Option<Hit>,
    hovered: Option<Hit>,
    tracking: bool,
    scroll: usize,
    paused: bool,
    pending: u32,
    next: Duration,
    active: Option<Duration>,
    can_break: bool,
    visible: bool,
    /// Estado real del valor de inicio con Windows en el registro (Fase 7).
    autostart: bool,
    scale: f32,
    hand: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
    renderer: Option<ui::render::Renderer>,
    formats: Option<Formats>,
    brushes: Option<Brushes>,
    graphics_error: Cell<bool>,
}

impl Panel {
    pub fn new(owner: HWND, settings: Settings) -> Result<Box<Self>> {
        ensure_class()?;

        let (x, y, width, height, dpi) = place();
        let hinstance = HINSTANCE(unsafe { GetModuleHandleW(None)?.0 });
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("EyeBreakPanel"),
                w!("Eye Break · Configuración"),
                WS_POPUP,
                x,
                y,
                width,
                height,
                None,
                None,
                Some(hinstance),
                None,
            )?
        };

        let mut renderer = match ui::render::Renderer::new(width, height) {
            Ok(renderer) => renderer,
            Err(error) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        let graphics = (|| -> Result<(Formats, Brushes)> {
            renderer.create_target(dpi)?;
            let dwrite: IDWriteFactory =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
            let formats = Formats::new(&dwrite)?;
            let rt = renderer.rt.as_ref().ok_or_else(Error::from_thread)?;
            let brushes = Brushes::new(rt)?;
            Ok((formats, brushes))
        })();
        let (formats, brushes) = match graphics {
            Ok(pair) => pair,
            Err(error) => {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        let hand = unsafe { LoadCursorW(None, IDC_HAND) }.unwrap_or_default();

        let mut panel = Box::new(Self {
            hwnd,
            owner,
            settings,
            tips: Tips::load(),
            tab: Tab::General,
            corner_open: false,
            focus: None,
            editing: String::new(),
            replace_on_type: false,
            dragging: None,
            pressed: None,
            hovered: None,
            tracking: false,
            scroll: 0,
            paused: false,
            pending: 0,
            next: Duration::ZERO,
            active: None,
            can_break: false,
            visible: false,
            autostart: autostart::is_enabled(),
            scale: dpi / 96.0,
            hand,
            renderer: Some(renderer),
            formats: Some(formats),
            brushes: Some(brushes),
            graphics_error: Cell::new(false),
        });

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *panel) as *mut Self as isize);
        }
        Ok(panel)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Muestra o trae al frente el panel.
    pub fn show(&mut self) {
        self.visible = true;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
                0,
                0,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(Some(self.hwnd));
        }
        self.paint();
        // El estado puede haber cambiado mientras estaba oculto.
        self.notify(PANEL_APPLY);
    }

    pub fn set_status(
        &mut self,
        paused: bool,
        pending: u32,
        next: Duration,
        active: Option<Duration>,
        can_break: bool,
    ) {
        if paused == self.paused
            && pending == self.pending
            && next.as_secs() == self.next.as_secs()
            && active.map(|value| value.as_secs()) == self.active.map(|value| value.as_secs())
            && can_break == self.can_break
        {
            return;
        }
        self.paused = paused;
        self.pending = pending;
        self.next = next;
        self.active = active;
        self.can_break = can_break;
        if self.visible {
            self.paint();
        }
    }

    fn notify(&self, code: u32) {
        unsafe {
            let _ = PostMessageW(
                Some(self.owner),
                WM_PANEL_EVENT,
                WPARAM(code as usize),
                LPARAM(0),
            );
        }
    }

    fn persist(&self) {
        self.settings.save();
        self.tips.save();
    }

    fn changed(&mut self) {
        self.settings.normalize();
        self.settings.save();
        self.notify(PANEL_APPLY);
        self.paint();
    }

    fn changed_live(&mut self) {
        self.settings.normalize();
        self.notify(PANEL_APPLY);
        self.paint();
    }

    fn close(&mut self) {
        self.commit_focus();
        self.persist();
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.notify(PANEL_CLOSED);
    }

    fn commit_focus(&mut self) {
        let Some(focus) = self.focus.take() else {
            return;
        };
        match focus {
            Focus::Field(field) => {
                if let Ok(value) = self.editing.trim().parse::<u32>() {
                    field.set(&mut self.settings, value);
                    self.settings.normalize();
                    self.settings.save();
                    self.notify(PANEL_APPLY);
                }
                self.editing.clear();
                self.replace_on_type = false;
                self.paint();
            }
            Focus::TipInput => {
                let text = self.editing.trim().to_string();
                self.editing.clear();
                if !text.is_empty() {
                    self.add_tip(&text);
                }
                self.paint();
            }
        }
    }

    fn add_tip(&mut self, text: &str) {
        self.tips.add(text);
        // El tip nuevo va al final: despliega la lista para que se vea.
        self.scroll = self.tips.items().len().saturating_sub(VISIBLE_TIPS);
        self.notify(PANEL_TIPS);
        self.paint();
    }

    // --- entrada ---------------------------------------------------------

    fn on_mouse_move(&mut self, x: i32, y: i32) {
        let (x, y) = self.to_dips(x, y);

        if let Some(slider) = self.dragging {
            self.drag_slider(slider, x);
        }

        let hit = self.hit_test(x, y);
        if hit != self.hovered {
            self.hovered = hit;
            self.paint();
        }

        if !self.tracking {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            self.tracking = true;
        }
    }

    fn on_mouse_leave(&mut self) {
        self.tracking = false;
        if self.hovered.take().is_some() {
            self.paint();
        }
    }

    fn on_button_down(&mut self, x: i32, y: i32) {
        let (x, y) = self.to_dips(x, y);

        if self.corner_open {
            if let Some(hit @ Hit::CornerOption(_)) = self.hit_test(x, y) {
                self.activate(hit);
            } else {
                self.corner_open = false;
                self.paint();
            }
            return;
        }

        // Un clic fuera del campo enfocado confirma lo escrito.
        if let Some(Focus::Field(field)) = self.focus
            && !contains(FIELD_X, field_y(field), FIELD_W, FIELD_H, x, y)
        {
            self.commit_focus();
        }

        let Some(hit) = self.hit_test(x, y) else {
            return;
        };

        match hit {
            Hit::Volume | Hit::Opacity => {
                self.dragging = Some(if hit == Hit::Volume {
                    Slider::Volume
                } else {
                    Slider::Opacity
                });
                unsafe {
                    let _ = SetCapture(self.hwnd);
                }
                self.drag_slider(
                    if hit == Hit::Volume {
                        Slider::Volume
                    } else {
                        Slider::Opacity
                    },
                    x,
                );
            }
            Hit::Field(field) => {
                self.focus = Some(Focus::Field(field));
                self.editing = field.value(&self.settings).to_string();
                self.replace_on_type = true;
                self.paint();
            }
            Hit::TipInput => {
                self.focus = Some(Focus::TipInput);
                self.paint();
            }
            _ => {
                self.pressed = Some(hit);
                unsafe {
                    let _ = SetCapture(self.hwnd);
                }
                self.paint();
            }
        }
    }

    fn on_button_up(&mut self, x: i32, y: i32) {
        let (x, y) = self.to_dips(x, y);
        // Se toma el estado antes de soltar la captura: Windows puede enviar
        // WM_CAPTURECHANGED de forma síncrona y limpiar estos campos.
        let slider = self.dragging.take();
        let pressed = self.pressed.take();
        unsafe {
            let _ = ReleaseCapture();
        }

        if let Some(slider) = slider {
            self.drag_slider(slider, x);
            self.settings.save();
            self.paint();
            return;
        }

        if let Some(hit) = self.hit_test(x, y)
            && pressed == Some(hit)
        {
            self.activate(hit);
        }
        self.paint();
    }

    fn on_wheel(&mut self, delta: i32, x: i32, y: i32) {
        let (x, y) = self.to_dips(x, y);
        let step = if delta > 0 { 1 } else { -1 };

        if self.tab == Tab::Tips && contains(PAD, LIST_TOP, INNER, list_height(), x, y) {
            let max = self.tips.items().len().saturating_sub(VISIBLE_TIPS);
            self.scroll = (self.scroll as i32 + step).clamp(0, max as i32) as usize;
            self.paint();
            return;
        }

        if let Some(field) = self.field_at(x, y) {
            let value = field.value(&self.settings) as i32 + step;
            field.set(&mut self.settings, value.max(0) as u32);
            self.changed();
        }
    }

    fn on_key(&mut self, key: u32) {
        match key {
            key if key == VK_RETURN.0 as u32 => self.commit_focus(),
            key if key == VK_ESCAPE.0 as u32 => {
                if self.corner_open {
                    self.corner_open = false;
                } else {
                    self.focus = None;
                    self.editing.clear();
                    self.replace_on_type = false;
                }
                self.paint();
            }
            key if key == VK_BACK.0 as u32 => {
                if self.focus.is_some() {
                    self.replace_on_type = false;
                    self.editing.pop();
                    self.paint();
                }
            }
            key if key == VK_UP.0 as u32 || key == VK_DOWN.0 as u32 => {
                if let Some(Focus::Field(field)) = self.focus {
                    let step = if key == VK_UP.0 as u32 { 1 } else { -1 };
                    let value = field.value(&self.settings) as i32 + step;
                    field.set(&mut self.settings, value.max(0) as u32);
                    self.editing = field.value(&self.settings).to_string();
                    self.replace_on_type = true;
                    self.changed();
                }
            }
            _ => {}
        }
    }

    fn on_char(&mut self, code: u16) {
        let Some(character) = char::from_u32(u32::from(code)) else {
            return;
        };
        if character.is_control() {
            return;
        }
        match self.focus {
            Some(Focus::Field(_)) if !character.is_ascii_digit() => {}
            Some(Focus::Field(_)) if self.editing.len() >= 4 => {}
            Some(_) if self.editing.chars().count() >= 90 => {}
            Some(_) => {
                if self.replace_on_type {
                    self.editing.clear();
                    self.replace_on_type = false;
                }
                self.editing.push(character);
                self.paint();
            }
            None => {}
        }
    }

    fn drag_slider(&mut self, slider: Slider, x: f32) {
        let start = PAD;
        let ratio = ((x - start) / SLIDER_W).clamp(0.0, 1.0);
        let value = (ratio * 100.0).round() as u8;
        match slider {
            Slider::Volume => self.settings.volume = value,
            Slider::Opacity => self.settings.opacity = value.clamp(10, 100),
        }
        self.changed_live();
    }

    fn activate(&mut self, hit: Hit) {
        match hit {
            Hit::Minimize => {
                self.commit_focus();
                self.persist();
                self.visible = false;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            Hit::Close | Hit::FooterClose => self.close(),
            Hit::Exit => {
                self.persist();
                self.notify(PANEL_EXIT);
            }
            Hit::Tab(tab) => {
                self.commit_focus();
                self.tab = tab;
                self.focus = None;
                self.corner_open = false;
                self.paint();
            }
            Hit::Pause => self.notify(PANEL_PAUSE),
            Hit::TakeShort => self.notify(PANEL_SHORT),
            Hit::TakeLong => self.notify(PANEL_LONG),
            Hit::ToggleSound => {
                self.settings.sound_enabled = !self.settings.sound_enabled;
                self.changed();
            }
            Hit::ToggleAlert => {
                self.settings.alert_in_fullscreen = !self.settings.alert_in_fullscreen;
                self.changed();
            }
            Hit::ToggleAutostart => {
                let wanted = !self.autostart;
                if let Err(error) = autostart::set_enabled(wanted) {
                    log::debug(&format!(
                        "[eye-break] no se pudo cambiar el inicio con Windows: {error}"
                    ));
                }
                self.autostart = autostart::is_enabled();
                self.paint();
            }
            Hit::Corner => {
                self.corner_open = !self.corner_open;
                self.paint();
            }
            Hit::CornerOption(index) => {
                self.settings.corner = Corner::ALL[index.min(Corner::ALL.len() - 1)];
                self.corner_open = false;
                self.changed();
            }
            Hit::DismissCorner => {
                self.corner_open = false;
                self.paint();
            }
            Hit::Field(field) => {
                self.focus = Some(Focus::Field(field));
                self.editing = field.value(&self.settings).to_string();
                self.replace_on_type = true;
                self.paint();
            }
            Hit::TipRemove(index) => {
                let index = self.scroll + index;
                self.tips.remove(index);
                let max = self.tips.items().len().saturating_sub(VISIBLE_TIPS);
                self.scroll = self.scroll.min(max);
                self.notify(PANEL_TIPS);
                self.paint();
            }
            Hit::TipInput => {
                self.focus = Some(Focus::TipInput);
                self.paint();
            }
            Hit::TipAdd => {
                let text = self.editing.trim().to_string();
                self.editing.clear();
                self.focus = None;
                if !text.is_empty() {
                    self.add_tip(&text);
                } else {
                    self.paint();
                }
            }
            Hit::TipRestore => {
                self.tips.restore();
                self.scroll = 0;
                self.notify(PANEL_TIPS);
                self.paint();
            }
            Hit::Volume | Hit::Opacity => {}
        }
    }

    fn field_at(&self, x: f32, y: f32) -> Option<Field> {
        [
            Field::ShortEvery,
            Field::ShortDuration,
            Field::LongEvery,
            Field::LongDuration,
            Field::Intermediate,
            Field::IdleShort,
            Field::IdleLong,
            Field::Postpone,
        ]
        .into_iter()
        .find(|&field| contains(FIELD_X, field_y(field), FIELD_W, FIELD_H, x, y))
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<Hit> {
        if self.corner_open {
            for index in 0..Corner::ALL.len() {
                let y0 = corner_y() + 32.0 + index as f32 * 28.0;
                if contains(COMBO_X, y0, COMBO_W, 28.0, x, y) {
                    return Some(Hit::CornerOption(index));
                }
            }
            return Some(Hit::DismissCorner);
        }

        if y < TITLE_H {
            if contains(PANEL_W - PAD - 24.0, 8.0, 24.0, 24.0, x, y) {
                return Some(Hit::Close);
            }
            if contains(PANEL_W - PAD - 56.0, 8.0, 24.0, 24.0, x, y) {
                return Some(Hit::Minimize);
            }
            return None;
        }

        if contains(PAD, STATUS_Y + 28.0, 96.0, ACTION_H, x, y) {
            return Some(Hit::Pause);
        }
        if contains(PAD + 106.0, STATUS_Y + 28.0, 160.0, ACTION_H, x, y) {
            return Some(Hit::TakeShort);
        }
        if contains(PAD + 276.0, STATUS_Y + 28.0, 160.0, ACTION_H, x, y) {
            return Some(Hit::TakeLong);
        }

        if (TABS_Y..TABS_Y + 34.0).contains(&y) {
            if (PAD..PAD + 64.0).contains(&x) {
                return Some(Hit::Tab(Tab::General));
            }
            if (PAD + 74.0..PAD + 142.0).contains(&x) {
                return Some(Hit::Tab(Tab::Tiempos));
            }
            if (PAD + 152.0..PAD + 192.0).contains(&x) {
                return Some(Hit::Tab(Tab::Tips));
            }
        }

        match self.tab {
            Tab::General => {
                if contains(PAD, 208.0, INNER, 38.0, x, y) {
                    return Some(Hit::ToggleSound);
                }
                if contains(PAD, 252.0, INNER, 38.0, x, y) {
                    return Some(Hit::ToggleAlert);
                }
                if contains(PAD, 296.0, SLIDER_W, 32.0, x, y) {
                    return Some(Hit::Volume);
                }
                if contains(COMBO_X, corner_y(), COMBO_W, FIELD_H, x, y) {
                    return Some(Hit::Corner);
                }
                if contains(PAD, 420.0, SLIDER_W, 32.0, x, y) {
                    return Some(Hit::Opacity);
                }
                if contains(PAD, 516.0, INNER, 38.0, x, y) {
                    return Some(Hit::ToggleAutostart);
                }
            }
            Tab::Tiempos => {
                if let Some(field) = self.field_at(x, y) {
                    return Some(Hit::Field(field));
                }
            }
            Tab::Tips => {
                if contains(PAD, LIST_TOP, INNER, list_height(), x, y) {
                    let row = ((y - LIST_TOP) / TIP_ROW_H) as usize;
                    if x >= PANEL_W - PAD - 34.0 && self.scroll + row < self.tips.items().len() {
                        return Some(Hit::TipRemove(row));
                    }
                    return None;
                }
                if contains(PAD, 576.0, INNER - 100.0, 34.0, x, y) {
                    return Some(Hit::TipInput);
                }
                if contains(PANEL_W - PAD - 92.0, 576.0, 92.0, 34.0, x, y) {
                    return Some(Hit::TipAdd);
                }
                if contains(PAD, 620.0, 220.0, 24.0, x, y) {
                    return Some(Hit::TipRestore);
                }
            }
        }

        if contains(PAD, FOOTER_Y + 10.0, 150.0, 32.0, x, y) {
            return Some(Hit::Exit);
        }
        if contains(PANEL_W - PAD - 84.0, FOOTER_Y + 10.0, 84.0, 32.0, x, y) {
            return Some(Hit::FooterClose);
        }

        None
    }

    fn to_dips(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }

    // --- dibujo ----------------------------------------------------------

    fn paint(&self) {
        let (Some(renderer), Some(formats), Some(brushes)) = (
            self.renderer.as_ref(),
            self.formats.as_ref(),
            self.brushes.as_ref(),
        ) else {
            return;
        };
        let Some(rt) = renderer.rt.as_ref() else {
            return;
        };

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            ui::fill_rounded(rt, &brushes.card, 0.0, 0.0, PANEL_W, PANEL_H, RADIUS);
            ui::stroke_rounded(
                rt,
                &brushes.border,
                0.5,
                0.5,
                PANEL_W - 1.0,
                PANEL_H - 1.0,
                RADIUS,
                1.0,
            );
            // Línea del pie y de las pestañas.
            ui::fill_rounded(rt, &brushes.border, PAD, TITLE_H, INNER, 1.0, 0.0);
            ui::fill_rounded(rt, &brushes.border, PAD, FOOTER_Y, INNER, 1.0, 0.0);

            // Cabecera.
            ui::ring(rt, PAD + 10.0, 20.0, 8.0, 6.0, 2.2, &brushes.amber);
            ui::ring(rt, PAD + 10.0, 20.0, 3.0, 3.0, 2.0, &brushes.amber);
            ui::text(
                rt,
                "Eye Break · Configuración",
                &formats.title,
                PAD + 26.0,
                8.0,
                250.0,
                24.0,
                &brushes.strong,
            );
            self.window_buttons(rt, formats, brushes);
            self.status(rt, formats, brushes);

            self.actions(rt, formats, brushes);
            self.tabs(rt, formats, brushes);

            match self.tab {
                Tab::General => self.general(rt, formats, brushes),
                Tab::Tiempos => self.tiempos(rt, formats, brushes),
                Tab::Tips => self.tips_tab(rt, formats, brushes),
            }

            self.footer(rt, formats, brushes);

            if self.corner_open {
                self.corner_menu(rt, formats, brushes);
            }

            let _ = rt.EndDraw(None, None);
        }

        self.update_layered();
    }

    fn window_buttons(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        if self.hovered == Some(Hit::Minimize) {
            ui::fill_rounded(
                rt,
                &brushes.track,
                PANEL_W - PAD - 56.0,
                8.0,
                24.0,
                24.0,
                6.0,
            );
        }
        if self.hovered == Some(Hit::Close) {
            ui::fill_rounded(
                rt,
                &brushes.track,
                PANEL_W - PAD - 24.0,
                8.0,
                24.0,
                24.0,
                6.0,
            );
        }
        ui::text(
            rt,
            "–",
            &formats.window,
            PANEL_W - PAD - 56.0,
            8.0,
            24.0,
            24.0,
            &brushes.muted,
        );
        ui::text(
            rt,
            "×",
            &formats.window,
            PANEL_W - PAD - 24.0,
            8.0,
            24.0,
            24.0,
            &brushes.muted,
        );
    }

    fn status(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        let (color, state) = if self.paused {
            (ui::MUTED, "En pausa")
        } else {
            (0x3FB950, "Activo")
        };
        let dot = if color == ui::MUTED {
            &brushes.muted
        } else {
            &brushes.green
        };
        ui::fill_rounded(rt, dot, PAD + 2.0, 61.0, 8.0, 8.0, 4.0);
        ui::text(
            rt,
            state,
            &formats.status,
            PAD + 16.0,
            STATUS_Y,
            70.0,
            22.0,
            &brushes.body,
        );
        let detail = if let Some(remaining) = self.active {
            format!("· Descanso en curso · {} s", remaining.as_secs())
        } else {
            let minutes = self.next.as_secs().div_ceil(60);
            format!("· Próximo descanso en {minutes} min")
        };
        ui::text(
            rt,
            &detail,
            &formats.hint,
            PAD + 82.0,
            STATUS_Y + 2.0,
            300.0,
            20.0,
            &brushes.muted,
        );

        if self.pending > 0 {
            let label = if self.pending == 1 {
                "1 pendiente".to_string()
            } else {
                format!("{} pendientes", self.pending)
            };
            let width = 100.0;
            let x = PANEL_W - PAD - width;
            ui::fill_rounded(rt, &brushes.track, x, STATUS_Y - 1.0, width, 22.0, 11.0);
            ui::text(
                rt,
                &label,
                &formats.badge,
                x,
                STATUS_Y - 1.0,
                width,
                22.0,
                &brushes.amber,
            );
        }
    }

    fn actions(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        let y = STATUS_Y + 28.0;
        let pause = if self.paused { "Reanudar" } else { "Pausar" };
        button(
            rt,
            formats,
            brushes,
            PAD,
            y,
            96.0,
            ACTION_H,
            pause,
            self.hovered == Some(Hit::Pause),
            self.pressed == Some(Hit::Pause),
            true,
        );
        button(
            rt,
            formats,
            brushes,
            PAD + 106.0,
            y,
            160.0,
            ACTION_H,
            "Descanso corto ahora",
            self.hovered == Some(Hit::TakeShort),
            self.pressed == Some(Hit::TakeShort),
            self.can_break,
        );
        button(
            rt,
            formats,
            brushes,
            PAD + 276.0,
            y,
            160.0,
            ACTION_H,
            "Descanso largo ahora",
            self.hovered == Some(Hit::TakeLong),
            self.pressed == Some(Hit::TakeLong),
            self.can_break,
        );
    }

    fn tabs(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        let tabs = [
            (Tab::General, "General", PAD, 58.0),
            (Tab::Tiempos, "Tiempos", PAD + 74.0, 64.0),
            (Tab::Tips, "Tips", PAD + 152.0, 32.0),
        ];
        for (tab, label, x, width) in tabs {
            let active = tab == self.tab;
            ui::text(
                rt,
                label,
                &formats.tab,
                x,
                TABS_Y,
                width + 10.0,
                28.0,
                if active {
                    &brushes.strong
                } else {
                    &brushes.muted
                },
            );
            if active {
                ui::fill_rounded(rt, &brushes.amber, x, TABS_Y + 28.0, width, 2.0, 1.0);
            }
        }
    }

    fn general(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        section(rt, formats, brushes, "INICIO Y SONIDO", CONTENT_Y);
        self.toggle_row(
            rt,
            formats,
            brushes,
            208.0,
            "Sonidos de aviso",
            "Suena al iniciar y al final de la cuenta regresiva.",
            self.settings.sound_enabled,
            Hit::ToggleSound,
        );
        self.toggle_row(
            rt,
            formats,
            brushes,
            252.0,
            "Alerta sonora en pantalla completa",
            "Suena en lugar de mostrar la ventana.",
            self.settings.alert_in_fullscreen,
            Hit::ToggleAlert,
        );
        self.slider_row(
            rt,
            formats,
            brushes,
            296.0,
            "Volumen",
            u32::from(self.settings.volume),
            Hit::Volume,
        );

        section(rt, formats, brushes, "ASPECTO DEL AVISO", 360.0);
        ui::text(
            rt,
            "Esquina del aviso",
            &formats.body,
            PAD,
            384.0,
            200.0,
            22.0,
            &brushes.body,
        );
        self.combo(rt, formats, brushes);
        self.slider_row(
            rt,
            formats,
            brushes,
            420.0,
            "Opacidad del fondo",
            u32::from(self.settings.opacity),
            Hit::Opacity,
        );
        ui::text(
            rt,
            "Solo afecta al fondo: el texto y los botones quedan opacos.",
            &formats.hint,
            PAD,
            458.0,
            INNER,
            18.0,
            &brushes.muted,
        );

        section(rt, formats, brushes, "SISTEMA", 492.0);
        self.toggle_row(
            rt,
            formats,
            brushes,
            516.0,
            "Iniciar con Windows",
            "Arranca Eye Break al iniciar sesión.",
            self.autostart,
            Hit::ToggleAutostart,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn toggle_row(
        &self,
        rt: &ID2D1RenderTarget,
        formats: &Formats,
        brushes: &Brushes,
        y: f32,
        label: &str,
        hint: &str,
        on: bool,
        hit: Hit,
    ) {
        ui::text(
            rt,
            label,
            &formats.body,
            PAD,
            y,
            INNER - 60.0,
            20.0,
            &brushes.body,
        );
        ui::text(
            rt,
            hint,
            &formats.hint,
            PAD,
            y + 19.0,
            INNER - 60.0,
            17.0,
            &brushes.muted,
        );
        toggle(
            rt,
            brushes,
            PANEL_W - PAD - SWITCH_W,
            y,
            on,
            true,
            self.hovered == Some(hit),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn slider_row(
        &self,
        rt: &ID2D1RenderTarget,
        formats: &Formats,
        brushes: &Brushes,
        y: f32,
        label: &str,
        value: u32,
        hit: Hit,
    ) {
        ui::text(rt, label, &formats.body, PAD, y, 220.0, 22.0, &brushes.body);
        ui::text(
            rt,
            &format!("{value} %"),
            &formats.value,
            PANEL_W - PAD - 60.0,
            y,
            60.0,
            22.0,
            &brushes.muted,
        );
        slider(
            rt,
            brushes,
            PAD,
            y + 28.0,
            SLIDER_W,
            value,
            self.hovered == Some(hit) || self.dragging == slider_of(hit),
        );
    }

    fn combo(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        let y = corner_y();
        ui::fill_rounded(rt, &brushes.track, COMBO_X, y, COMBO_W, FIELD_H, 7.0);
        ui::stroke_rounded(
            rt,
            &brushes.button_border,
            COMBO_X + 0.5,
            y + 0.5,
            COMBO_W - 1.0,
            FIELD_H - 1.0,
            7.0,
            1.0,
        );
        ui::text(
            rt,
            self.settings.corner.label(),
            &formats.body_middle,
            COMBO_X + 12.0,
            y,
            COMBO_W - 36.0,
            FIELD_H,
            &brushes.body,
        );
        ui::text(
            rt,
            "▾",
            &formats.badge_middle,
            COMBO_X + COMBO_W - 26.0,
            y,
            18.0,
            FIELD_H,
            &brushes.muted,
        );
    }

    fn corner_menu(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        let y = corner_y() + 32.0;
        let height = Corner::ALL.len() as f32 * 28.0;
        ui::fill_rounded(rt, &brushes.menu, COMBO_X, y, COMBO_W, height, 7.0);
        ui::stroke_rounded(
            rt,
            &brushes.button_border,
            COMBO_X + 0.5,
            y + 0.5,
            COMBO_W - 1.0,
            height - 1.0,
            7.0,
            1.0,
        );
        for (index, corner) in Corner::ALL.into_iter().enumerate() {
            let row_y = y + index as f32 * 28.0;
            if corner == self.settings.corner {
                ui::fill_rounded(
                    rt,
                    &brushes.track,
                    COMBO_X + 4.0,
                    row_y + 2.0,
                    COMBO_W - 8.0,
                    24.0,
                    5.0,
                );
            }
            ui::text(
                rt,
                corner.label(),
                &formats.body_middle,
                COMBO_X + 12.0,
                row_y,
                COMBO_W - 24.0,
                28.0,
                if corner == self.settings.corner {
                    &brushes.strong
                } else {
                    &brushes.body
                },
            );
        }
    }

    fn tiempos(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        section(rt, formats, brushes, "DESCANSO CORTO", CONTENT_Y);
        self.field_row(
            rt,
            formats,
            brushes,
            "Cada",
            Field::ShortEvery,
            "Se repite durante el día.",
        );
        self.field_row(
            rt,
            formats,
            brushes,
            "Dura",
            Field::ShortDuration,
            "Tiempo para mirar lejos.",
        );

        section(rt, formats, brushes, "DESCANSO LARGO", 292.0);
        self.field_row(
            rt,
            formats,
            brushes,
            "Cada (tiempo de uso)",
            Field::LongEvery,
            "Se limpia la cuenta larga.",
        );
        self.field_row(
            rt,
            formats,
            brushes,
            "Dura",
            Field::LongDuration,
            "Levantarse, estirar y beber agua.",
        );

        section(
            rt,
            formats,
            brushes,
            "DESCANSO INTERMEDIO (2 PENDIENTES)",
            396.0,
        );
        self.field_row(
            rt,
            formats,
            brushes,
            "Dura",
            Field::Intermediate,
            "Se usa al canjear dos pendientes.",
        );

        section(rt, formats, brushes, "INACTIVIDAD Y POSPONER", 468.0);
        self.field_row(
            rt,
            formats,
            brushes,
            "Contar descanso corto tras",
            Field::IdleShort,
            "Sin teclado, mouse ni audio.",
        );
        self.field_row(
            rt,
            formats,
            brushes,
            "Contar descanso largo tras",
            Field::IdleLong,
            "Borra también la cuenta corta.",
        );

        ui::fill_rounded(rt, &brushes.track, PAD, 568.0, INNER, 44.0, 7.0);
        ui::fill_rounded(rt, &brushes.amber, PAD, 568.0, 3.0, 44.0, 1.5);
        ui::text(
            rt,
            "Si lees un PDF o ves un video sin sonido, usa pantalla completa:",
            &formats.hint,
            PAD + 12.0,
            573.0,
            INNER - 24.0,
            16.0,
            &brushes.body,
        );
        ui::text(
            rt,
            "sin teclado, mouse ni audio, Eye Break lo toma como descanso.",
            &formats.hint,
            PAD + 12.0,
            589.0,
            INNER - 24.0,
            16.0,
            &brushes.muted,
        );

        self.field_row(
            rt,
            formats,
            brushes,
            "Posponer por",
            Field::Postpone,
            "Una sola vez por descanso.",
        );
    }

    fn field_row(
        &self,
        rt: &ID2D1RenderTarget,
        formats: &Formats,
        brushes: &Brushes,
        label: &str,
        field: Field,
        hint: &str,
    ) {
        let y = field_y(field);
        ui::text(
            rt,
            label,
            &formats.body,
            PAD,
            y,
            INNER - FIELD_W - 60.0,
            22.0,
            &brushes.body,
        );
        ui::text(
            rt,
            hint,
            &formats.hint,
            PAD,
            y + 17.0,
            INNER - FIELD_W - 60.0,
            16.0,
            &brushes.muted,
        );
        let focused = self.focus == Some(Focus::Field(field));
        let value = if focused {
            self.editing.clone()
        } else {
            field.value(&self.settings).to_string()
        };
        ui::fill_rounded(rt, &brushes.track, FIELD_X, y - 2.0, FIELD_W, FIELD_H, 7.0);
        ui::stroke_rounded(
            rt,
            if focused {
                &brushes.amber
            } else {
                &brushes.button_border
            },
            FIELD_X + 0.5,
            y - 1.5,
            FIELD_W - 1.0,
            FIELD_H - 1.0,
            7.0,
            1.0,
        );
        ui::text(
            rt,
            &value,
            &formats.value,
            FIELD_X,
            y - 2.0,
            FIELD_W,
            FIELD_H,
            &brushes.strong,
        );
        ui::text(
            rt,
            field.unit(),
            &formats.hint,
            FIELD_X + FIELD_W + 10.0,
            y,
            30.0,
            22.0,
            &brushes.muted,
        );
    }

    fn tips_tab(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        section(rt, formats, brushes, "TIPS DE DESCANSO", CONTENT_Y);
        ui::text(
            rt,
            "Se elige uno al azar en cada descanso.",
            &formats.hint,
            PAD,
            208.0,
            INNER,
            18.0,
            &brushes.muted,
        );

        let height = list_height();
        ui::fill_rounded(rt, &brushes.track, PAD, LIST_TOP, INNER, height, 8.0);

        let items = self.tips.items();
        for row in 0..VISIBLE_TIPS {
            let index = self.scroll + row;
            let Some(tip) = items.get(index) else {
                break;
            };
            let y = LIST_TOP + row as f32 * TIP_ROW_H;
            if row > 0 {
                ui::fill_rounded(rt, &brushes.border, PAD + 10.0, y, INNER - 20.0, 1.0, 0.0);
            }
            ui::text(
                rt,
                &tip.category,
                &formats.tip_category,
                PAD + 12.0,
                y + 4.0,
                120.0,
                30.0,
                &brushes.amber,
            );
            ui::text(
                rt,
                &tip.text,
                &formats.body,
                PAD + 132.0,
                y + 4.0,
                INNER - 176.0,
                30.0,
                &brushes.body,
            );
            let close_hovered = self.hovered == Some(Hit::TipRemove(row));
            ui::text(
                rt,
                "×",
                &formats.button,
                PANEL_W - PAD - 34.0,
                y + 2.0,
                24.0,
                32.0,
                if close_hovered {
                    &brushes.strong
                } else {
                    &brushes.muted
                },
            );
        }

        // Campo para añadir.
        let focused = self.focus == Some(Focus::TipInput);
        ui::fill_rounded(rt, &brushes.track, PAD, 576.0, INNER - 100.0, 34.0, 7.0);
        ui::stroke_rounded(
            rt,
            if focused {
                &brushes.amber
            } else {
                &brushes.button_border
            },
            PAD + 0.5,
            576.5,
            INNER - 101.0,
            33.0,
            7.0,
            1.0,
        );
        let text = if self.editing.is_empty() && !focused {
            "Escribe un tip nuevo..."
        } else {
            self.editing.as_str()
        };
        ui::text(
            rt,
            text,
            &formats.body_middle,
            PAD + 12.0,
            576.0,
            INNER - 124.0,
            34.0,
            if self.editing.is_empty() && !focused {
                &brushes.muted
            } else {
                &brushes.strong
            },
        );
        button(
            rt,
            formats,
            brushes,
            PANEL_W - PAD - 92.0,
            576.0,
            92.0,
            34.0,
            "Añadir",
            self.hovered == Some(Hit::TipAdd),
            self.pressed == Some(Hit::TipAdd),
            true,
        );

        ui::text(
            rt,
            "Restaurar tips por defecto",
            &formats.body,
            PAD,
            622.0,
            240.0,
            20.0,
            if self.hovered == Some(Hit::TipRestore) {
                &brushes.strong
            } else {
                &brushes.muted
            },
        );
    }

    fn footer(&self, rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes) {
        ui::text(
            rt,
            "Salir de Eye Break",
            &formats.body,
            PAD,
            FOOTER_Y + 16.0,
            150.0,
            22.0,
            if self.hovered == Some(Hit::Exit) {
                &brushes.strong
            } else {
                &brushes.muted
            },
        );
        ui::text(
            rt,
            "Los cambios se aplican al instante.",
            &formats.hint,
            PAD + 150.0,
            FOOTER_Y + 18.0,
            220.0,
            20.0,
            &brushes.muted,
        );
        button(
            rt,
            formats,
            brushes,
            PANEL_W - PAD - 84.0,
            FOOTER_Y + 10.0,
            84.0,
            32.0,
            "Cerrar",
            self.hovered == Some(Hit::FooterClose),
            self.pressed == Some(Hit::FooterClose),
            true,
        );
    }

    fn update_layered(&self) {
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        if let Err(error) = renderer.copy_to_dib() {
            if !self.graphics_error.replace(true) {
                log::debug(&format!("[eye-break] no se pudo copiar el panel: {error}"));
            }
            return;
        }

        unsafe {
            let screen = GetDC(None);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE {
                cx: renderer.width,
                cy: renderer.height,
            };
            let source = POINT { x: 0, y: 0 };
            if let Err(error) = UpdateLayeredWindow(
                self.hwnd,
                Some(screen),
                None,
                Some(&size),
                Some(renderer.dc),
                Some(&source),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            ) {
                log::debug(&format!(
                    "[eye-break] UpdateLayeredWindow (panel) falló: {error}"
                ));
            }
            ReleaseDC(None, screen);
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
        self.brushes = None;
        self.formats = None;
        self.renderer = None;
    }
}

// --- posiciones -----------------------------------------------------------

fn field_y(field: Field) -> f32 {
    match field {
        Field::ShortEvery => 212.0,
        Field::ShortDuration => 256.0,
        Field::LongEvery => 318.0,
        Field::LongDuration => 362.0,
        Field::Intermediate => 422.0,
        Field::IdleShort => 494.0,
        Field::IdleLong => 534.0,
        Field::Postpone => 624.0,
    }
}

fn corner_y() -> f32 {
    380.0
}

fn list_height() -> f32 {
    330.0
}

fn slider_of(hit: Hit) -> Option<Slider> {
    match hit {
        Hit::Volume => Some(Slider::Volume),
        Hit::Opacity => Some(Slider::Opacity),
        _ => None,
    }
}

fn contains(x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

// --- dibujo de controles --------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn button(
    rt: &ID2D1RenderTarget,
    formats: &Formats,
    brushes: &Brushes,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) {
    if hovered && enabled {
        ui::fill_rounded(rt, &brushes.track, x, y, w, h, 7.0);
    }
    ui::stroke_rounded(
        rt,
        if enabled {
            &brushes.button_border
        } else {
            &brushes.track
        },
        x + 0.5,
        y + 0.5,
        w - 1.0,
        h - 1.0,
        7.0,
        1.0,
    );
    let brush = if !enabled {
        &brushes.muted
    } else if pressed {
        &brushes.strong
    } else {
        &brushes.body
    };
    ui::text(rt, label, &formats.button, x, y, w, h, brush);
}

fn toggle(
    rt: &ID2D1RenderTarget,
    brushes: &Brushes,
    x: f32,
    y: f32,
    on: bool,
    enabled: bool,
    hovered: bool,
) {
    let track = if !enabled {
        &brushes.track
    } else if on {
        &brushes.amber
    } else if hovered {
        &brushes.button_border
    } else {
        &brushes.track
    };
    ui::fill_rounded(rt, track, x, y, SWITCH_W, SWITCH_H, SWITCH_H / 2.0);
    let knob_x = if on { x + SWITCH_W - 18.0 } else { x + 2.0 };
    ui::fill_rounded(
        rt,
        if enabled {
            &brushes.strong
        } else {
            &brushes.muted
        },
        knob_x,
        y + 2.0,
        18.0,
        18.0,
        9.0,
    );
}

fn slider(
    rt: &ID2D1RenderTarget,
    brushes: &Brushes,
    x: f32,
    y: f32,
    width: f32,
    value: u32,
    active: bool,
) {
    let ratio = (value as f32 / 100.0).clamp(0.0, 1.0);
    ui::fill_rounded(rt, &brushes.track, x, y - 2.0, width, 4.0, 2.0);
    ui::fill_rounded(rt, &brushes.amber, x, y - 2.0, width * ratio, 4.0, 2.0);
    let knob = x + width * ratio;
    ui::fill_rounded(
        rt,
        if active {
            &brushes.strong
        } else {
            &brushes.body
        },
        knob - 7.0,
        y - 7.0,
        14.0,
        14.0,
        7.0,
    );
}

fn section(rt: &ID2D1RenderTarget, formats: &Formats, brushes: &Brushes, title: &str, y: f32) {
    ui::text(
        rt,
        title,
        &formats.section,
        PAD,
        y,
        INNER,
        16.0,
        &brushes.muted,
    );
}

// --- ventana --------------------------------------------------------------

fn place() -> (i32, i32, i32, i32, f32) {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);

        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi = if dpi_x >= 48 { dpi_x as f32 } else { 96.0 };
        let mut scale = dpi / 96.0;

        let work = if info.rcWork.right > info.rcWork.left && info.rcWork.bottom > info.rcWork.top {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: (PANEL_W * scale).round() as i32,
                bottom: (PANEL_H * scale).round() as i32,
            }
        };

        // En pantallas pequeñas el panel se reduce para que quepa entero.
        let work_width = (work.right - work.left) as f32;
        let work_height = (work.bottom - work.top) as f32;
        if work_width > 64.0 && work_height > 64.0 {
            let fits = ((work_width - 32.0) / PANEL_W).min((work_height - 32.0) / PANEL_H);
            scale = scale.min(fits).max(0.6);
        }

        let dpi = 96.0 * scale;
        let width = (PANEL_W * scale).round() as i32;
        let height = (PANEL_H * scale).round() as i32;
        let x = work.left + ((work.right - work.left - width) / 2).max(0);
        let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
        (x, y, width, height, dpi)
    }
}

fn ensure_class() -> Result<()> {
    static REGISTER: Once = Once::new();
    static OK: AtomicBool = AtomicBool::new(false);

    REGISTER.call_once(|| {
        let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
            return;
        };
        let class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: HINSTANCE(module.0),
            hIcon: HICON::default(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: w!("EyeBreakPanel"),
        };
        OK.store(unsafe { RegisterClassW(&class) } != 0, Ordering::Relaxed);
    });

    if OK.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Panel;
    if !ptr.is_null() {
        let panel = unsafe { &mut *ptr };
        match msg {
            WM_MOUSEMOVE => {
                let (x, y) = point(lparam);
                panel.on_mouse_move(x, y);
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                panel.on_mouse_leave();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point(lparam);
                panel.on_button_down(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = point(lparam);
                panel.on_button_up(x, y);
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok()
                    && unsafe { ScreenToClient(hwnd, &mut cursor) }.as_bool()
                {
                    panel.on_wheel(delta, cursor.x, cursor.y);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                panel.on_key(wparam.0 as u32);
                return LRESULT(0);
            }
            WM_CHAR => {
                panel.on_char(wparam.0 as u16);
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let value = lparam.0 as u32;
                let mut cursor = POINT {
                    x: (value & 0xFFFF) as u16 as i16 as i32,
                    y: ((value >> 16) & 0xFFFF) as u16 as i16 as i32,
                };
                if unsafe { ScreenToClient(hwnd, &mut cursor) }.as_bool() {
                    let (x, y) = panel.to_dips(cursor.x, cursor.y);
                    let over_button = contains(PANEL_W - PAD - 56.0, 8.0, 56.0, 24.0, x, y);
                    if y < TITLE_H && !over_button {
                        return LRESULT(HTCAPTION as isize);
                    }
                }
            }
            WM_SETCURSOR => {
                let mut cursor = POINT::default();
                if unsafe { GetCursorPos(&mut cursor) }.is_ok()
                    && unsafe { ScreenToClient(hwnd, &mut cursor) }.as_bool()
                {
                    let (x, y) = panel.to_dips(cursor.x, cursor.y);
                    if panel.hit_test(x, y).is_some() {
                        unsafe {
                            SetCursor(Some(panel.hand));
                        }
                        return LRESULT(1);
                    }
                }
            }
            WM_CAPTURECHANGED => {
                panel.dragging = None;
                panel.pressed = None;
                panel.paint();
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_CLOSE => {
                panel.close();
                return LRESULT(0);
            }
            WM_DESTROY => {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    let value = lparam.0 as u32;
    ((value & 0xFFFF) as i32, ((value >> 16) & 0xFFFF) as i32)
}

struct Formats {
    title: IDWriteTextFormat,
    status: IDWriteTextFormat,
    section: IDWriteTextFormat,
    body: IDWriteTextFormat,
    body_middle: IDWriteTextFormat,
    hint: IDWriteTextFormat,
    tab: IDWriteTextFormat,
    button: IDWriteTextFormat,
    value: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    badge_middle: IDWriteTextFormat,
    window: IDWriteTextFormat,
    tip_category: IDWriteTextFormat,
}

impl Formats {
    fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        Ok(Self {
            title: format(dwrite, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            status: format(dwrite, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            section: format(dwrite, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            body: format(dwrite, 13.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            body_middle: format_middle(dwrite, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            hint: format(dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL, false)?,
            tab: format(dwrite, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
            button: format(dwrite, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?,
            value: format(dwrite, 13.5, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            badge: format(dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            badge_middle: format_middle(dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL)?,
            window: format(dwrite, 15.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
            tip_category: format(dwrite, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?,
        })
    }
}

fn format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    centered: bool,
) -> Result<IDWriteTextFormat> {
    let format = create_format(dwrite, size, weight)?;
    unsafe {
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if centered {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else {
            let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
    }
    Ok(format)
}

/// Texto alineado a la izquierda y centrado verticalmente en su área.
fn format_middle(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat> {
    let format = create_format(dwrite, size, weight)?;
    unsafe {
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    Ok(format)
}

fn create_format(
    dwrite: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat> {
    unsafe {
        dwrite.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("es-ES"),
        )
    }
}

struct Brushes {
    card: ID2D1SolidColorBrush,
    border: ID2D1SolidColorBrush,
    amber: ID2D1SolidColorBrush,
    strong: ID2D1SolidColorBrush,
    body: ID2D1SolidColorBrush,
    muted: ID2D1SolidColorBrush,
    track: ID2D1SolidColorBrush,
    button_border: ID2D1SolidColorBrush,
    menu: ID2D1SolidColorBrush,
    green: ID2D1SolidColorBrush,
}

impl Brushes {
    fn new(rt: &ID2D1RenderTarget) -> Result<Self> {
        Ok(Self {
            card: brush(rt, ui::CARD_BG)?,
            border: brush(rt, ui::CARD_BORDER)?,
            amber: brush(rt, ui::AMBER)?,
            strong: brush(rt, ui::STRONG)?,
            body: brush(rt, ui::BODY)?,
            muted: brush(rt, ui::MUTED)?,
            track: brush(rt, ui::TRACK)?,
            button_border: brush(rt, ui::BUTTON_BORDER)?,
            menu: brush(rt, 0x23282F)?,
            green: brush(rt, 0x3FB950)?,
        })
    }
}

fn brush(rt: &ID2D1RenderTarget, hex: u32) -> Result<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&ui::color(hex), None) }
}
