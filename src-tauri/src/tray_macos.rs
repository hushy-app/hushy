//! The panel the menu bar icon opens on macOS: AppKit controls on one sheet of
//! Liquid Glass, or on the menu material before macOS 26. A client of the engine
//! like the window. What it says and where it goes is in `tray_panel`.
//!
//! Everything here runs on the main thread, which also runs the window's
//! commands. The engine's lock is held only to send a command or to read the
//! state, never while AppKit draws or while anything waits.

use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::Instant;

use block2::RcBlock;
use hushy_engine::{Command, Engine, Preset, State, Status, Theme};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    NSData, NSEdgeInsets, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString,
    NSTimer,
};
use tauri::tray::{MouseButtonState, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::lock::LockExt;
use crate::tray::{ID, REOPEN_AFTER};
use crate::tray_panel::{self as panel, Area};

const WIDTH: f64 = 300.0;
const RADIUS: f64 = 20.0;
/// Between the edge of the glass and the rows, whose corners follow the glass's.
const INSET: f64 = 6.0;
/// Between the edge of the glass and the text.
const PAD: f64 = 18.0;
const ROW: f64 = 28.0;
const PILL: f64 = 32.0;
/// How far the system draws the focus ring outside its control.
const RING: f64 = 4.0;
/// More presets than this scroll.
const ROWS_SHOWN: usize = 6;
/// Keeps a view the size of the one it is in.
const FILL: NSAutoresizingMaskOptions =
    NSAutoresizingMaskOptions::ViewWidthSizable.union(NSAutoresizingMaskOptions::ViewHeightSizable);
/// How often the level is read while the panel shows, in seconds.
const FRAME: f64 = 1.0 / 30.0;

thread_local! {
    /// The one panel, on the main thread.
    static PANEL: OnceCell<Retained<Panel>> = const { OnceCell::new() };
}

fn shared() -> Option<Retained<Panel>> {
    PANEL.with(|panel| panel.get().cloned())
}

/// Builds the panel, hidden, so that the first click shows it at once.
pub fn create(app: &AppHandle) {
    let mtm = MainThreadMarker::new().expect("setup runs on the main thread");
    PANEL.with(|panel| panel.get_or_init(|| Panel::new(app, mtm)).clone());
}

/// Either button opens or closes the panel, on the press, as menus do.
pub fn icon_event(_: &AppHandle, event: TrayIconEvent) {
    let TrayIconEvent::Click { button_state, .. } = event else {
        return;
    };
    let Some(panel) = shared() else { return };
    match button_state {
        MouseButtonState::Down => panel.toggle(),
        // Letting go of the button takes the highlight off the icon.
        MouseButtonState::Up => panel.highlight_icon(),
    }
}

/// Shows a change made elsewhere. From any thread; it does not wait.
pub fn refresh(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| {
        if let Some(panel) = shared().filter(|panel| panel.ivars().open.get()) {
            panel.render(&panel.state());
        }
    });
}

struct PanelIvars {
    app: AppHandle,
    views: OnceCell<Views>,
    /// Not the same as visible: the panel is still visible while it fades out.
    open: Cell<bool>,
    /// When it last closed because the user clicked elsewhere.
    closed_at: Cell<Option<Instant>>,
    /// Those the rows show now.
    presets: RefCell<Vec<Preset>>,
    running: Cell<bool>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    clicks: RefCell<Option<Retained<AnyObject>>>,
}

struct Views {
    content: Retained<Flipped>,
    mark: Retained<NSImageView>,
    name: Retained<NSTextField>,
    preset: Retained<NSTextField>,
    noise: Retained<NSTextField>,
    attention: Retained<NSImageView>,
    detail: Retained<NSTextField>,
    switch: Retained<Switch>,
    mute: Retained<Button>,
    bypass: Retained<Button>,
    input: Retained<NSTextField>,
    level: Retained<Level>,
    lines: [Retained<NSBox>; 2],
    heading: Retained<NSTextField>,
    scroll: Retained<NSScrollView>,
    list: Retained<Flipped>,
    rows: RefCell<Vec<Retained<Button>>>,
    open: Retained<Button>,
    quit: Retained<Button>,
}

define_class!(
    #[unsafe(super(NSPanel))]
    #[name = "HushyTrayPanel"]
    #[ivars = PanelIvars]
    struct Panel;

    impl Panel {
        // A borderless window takes no keys unless it says so.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign_key(&self) {
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            self.clicked_elsewhere();
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() != NSEventType::KeyDown || !self.key_down(event.keyCode()) {
                let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            }
        }

        #[unsafe(method(switchNoise:))]
        fn switch_noise(&self, _: Option<&AnyObject>) {
            let on = self.views().switch.state() == NSControlStateValueOn;
            self.act(Command::SetNoise(on));
        }

        #[unsafe(method(switchMute:))]
        fn switch_mute(&self, _: Option<&AnyObject>) {
            let on = self.views().mute.state() == NSControlStateValueOn;
            self.act(Command::SetMute(on));
        }

        #[unsafe(method(switchBypass:))]
        fn switch_bypass(&self, _: Option<&AnyObject>) {
            let on = self.views().bypass.state() == NSControlStateValueOn;
            self.act(Command::SetBypass(on));
        }

        #[unsafe(method(selectPreset:))]
        fn select_preset(&self, row: &Button) {
            let preset = self.ivars().presets.borrow().get(row.tag() as usize).cloned();
            if let Some(preset) = preset {
                self.act(Command::SelectPreset(preset.id));
            }
        }

        #[unsafe(method(openHushy:))]
        fn open_hushy(&self, _: Option<&AnyObject>) {
            self.close_panel();
            crate::open_window_soon(&self.ivars().app);
        }

        // The audio stops on `RunEvent::Exit`.
        #[unsafe(method(quitHushy:))]
        fn quit_hushy(&self, _: Option<&AnyObject>) {
            self.close_panel();
            self.ivars().app.exit(0);
        }

        #[unsafe(method(readLevel:))]
        fn read_level(&self, _: &NSTimer) {
            // Busy, the engine is asked again on the next frame.
            let meters = match self.engine().try_lock() {
                Ok(engine) => engine.meters(),
                Err(_) => return,
            };
            let running = self.ivars().running.get();
            self.views().level.show(running.then_some(meters.input.db));
        }
    }
);

impl Panel {
    fn new(app: &AppHandle, mtm: MainThreadMarker) -> Retained<Self> {
        let ivars = PanelIvars {
            app: app.clone(),
            views: OnceCell::new(),
            open: Cell::new(false),
            closed_at: Cell::new(None),
            presets: RefCell::default(),
            running: Cell::new(false),
            timer: RefCell::default(),
            clicks: RefCell::default(),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        let this: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: rect(0.0, 0.0, WIDTH, WIDTH),
                // Nonactivating: the app the user works in stays in front.
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: true,
            ]
        };
        // The thread's cell keeps it.
        unsafe { this.setReleasedWhenClosed(false) };
        this.setTitle(&NSString::from_str("Hushy"));
        this.setLevel(NSPopUpMenuWindowLevel);
        this.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        this.setHidesOnDeactivate(false);
        this.setOpaque(false);
        this.setBackgroundColor(Some(&NSColor::clearColor()));
        this.setHasShadow(true);

        let views = Views::new(&this, mtm);
        this.setContentView(Some(&backdrop(&views.content, mtm)));
        let _ = this.ivars().views.set(views);
        this
    }

    fn views(&self) -> &Views {
        self.ivars().views.get().expect("set as the panel is built")
    }

    fn engine(&self) -> tauri::State<'_, Mutex<Engine>> {
        self.ivars().app.state::<Mutex<Engine>>()
    }

    fn state(&self) -> State {
        self.engine().lock_ok().state()
    }

    /// Sends a command as the window does, and shows what it changed here and,
    /// through `show_changes`, everywhere else.
    fn act(&self, command: Command) {
        let state = {
            let engine = self.engine();
            let mut engine = engine.lock_ok();
            engine.send(command);
            let state = engine.state();
            crate::changed(&self.ivars().app, &state, None, true);
            state
        };
        self.render(&state);
    }

    fn toggle(&self) {
        let ivars = self.ivars();
        let just_closed = |at: Instant| at.elapsed() < REOPEN_AFTER;
        if ivars.open.get() {
            self.close_panel();
        } else if !ivars.closed_at.get().is_some_and(just_closed) {
            self.open_panel();
        }
    }

    fn open_panel(&self) {
        let ivars = self.ivars();
        ivars.open.set(true);
        self.render(&self.state());
        if let Some((icon, screen)) = self.icon_and_screen() {
            let (x, y) = panel::place(icon, screen, WIDTH);
            self.setFrameTopLeftPoint(NSPoint::new(x, y));
        }
        for button in self.views().buttons() {
            button.ivars().hovered.set(false);
        }
        // AppKit goes back to the user's style on its own, and a bar that stays
        // would take the place of the check marks.
        self.views()
            .scroll
            .setScrollerStyle(NSScrollerStyle::Overlay);
        for row in self.views().rows.borrow().iter().filter(|row| row.is_on()) {
            row.scroll_into_view();
        }
        self.makeKeyAndOrderFront(None);
        // The focus ring waits for the first press of Tab or an arrow key.
        self.makeFirstResponder(None);
        self.highlight_icon();

        // Also while the user scrolls the presets, hence the common modes.
        unsafe {
            let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
                FRAME,
                self,
                sel!(readLevel:),
                None,
                true,
            );
            NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            ivars.timer.replace(Some(timer));
        }
        // A click in another app may leave this panel the keys, so listen for it.
        let clicks = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown,
            &RcBlock::new(move |_: NonNull<NSEvent>| {
                if let Some(panel) = shared() {
                    panel.clicked_elsewhere();
                }
            }),
        );
        ivars.clicks.replace(clicks);
    }

    fn close_panel(&self) {
        let ivars = self.ivars();
        // First, because giving up the keys calls back here.
        if !ivars.open.replace(false) {
            return;
        }
        if let Some(timer) = ivars.timer.take() {
            timer.invalidate();
        }
        if let Some(clicks) = ivars.clicks.take() {
            unsafe { NSEvent::removeMonitor(&clicks) };
        }
        self.orderOut(None);
        self.highlight_icon();
    }

    fn clicked_elsewhere(&self) {
        if self.ivars().open.get() {
            self.ivars().closed_at.set(Some(Instant::now()));
            self.close_panel();
        }
    }

    /// Whether the panel used the key. The arrow keys move like Tab, also for
    /// those who have not turned on keyboard navigation in System Settings.
    fn key_down(&self, code: u16) -> bool {
        const RETURN: u16 = 36;
        const ENTER: u16 = 76;
        const ESCAPE: u16 = 53;
        const DOWN: u16 = 125;
        const UP: u16 = 126;
        match code {
            ESCAPE => self.close_panel(),
            DOWN => self.selectNextKeyView(None),
            UP => self.selectPreviousKeyView(None),
            RETURN | ENTER => {
                let focused = self.firstResponder();
                if let Some(control) = focused.and_then(|view| view.downcast::<NSControl>().ok()) {
                    unsafe { control.performClick(None) };
                }
            }
            _ => return false,
        }
        true
    }

    /// The menu bar icon and the free part of its screen.
    fn icon_and_screen(&self) -> Option<(Area, Area)> {
        let icon = self.ivars().app.tray_by_id(ID)?;
        icon.with_inner_tray_icon(|icon| {
            let mtm = MainThreadMarker::new()?;
            let window = icon.ns_status_item()?.button(mtm)?.window()?;
            let screen = window.screen().or_else(|| NSScreen::mainScreen(mtm))?;
            Some((area(window.frame()), area(screen.visibleFrame())))
        })
        .ok()?
    }

    /// The icon stays lit while the panel is open, as for a menu.
    fn highlight_icon(&self) {
        let open = self.ivars().open.get();
        if let Some(icon) = self.ivars().app.tray_by_id(ID) {
            let _ = icon.with_inner_tray_icon(move |icon| {
                let button = MainThreadMarker::new()
                    .and_then(|mtm| icon.ns_status_item().and_then(|item| item.button(mtm)));
                if let Some(button) = button {
                    button.highlight(open);
                }
            });
        }
    }

    fn render(&self, state: &State) {
        let ivars = self.ivars();
        let views = self.views();
        ivars.running.set(state.status == Status::Running);

        let look = state.appearance;
        let appearance = match look.theme {
            Theme::Dark => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
            Theme::Light => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
            // Without one of its own, the panel follows the computer.
            Theme::System => None,
        };
        self.setAppearance(appearance.as_deref());
        let still = look.reduce_motion
            || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        self.setAnimationBehavior(if still {
            NSWindowAnimationBehavior::None
        } else {
            NSWindowAnimationBehavior::UtilityWindow
        });
        // High contrast brightens the secondary text, as in the window.
        let secondary = if look.high_contrast {
            NSColor::labelColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        for label in [&views.preset, &views.detail, &views.input, &views.heading] {
            label.setTextColor(Some(&secondary));
        }

        let preset = state
            .presets
            .iter()
            .find(|p| Some(&p.id) == state.preset.as_ref());
        set_text(&views.preset, preset.map_or("", |p| &p.name));
        views.switch.setState(on_off(state.noise));
        let detail = panel::detail(state);
        set_text(&views.detail, &detail.text);
        views.attention.setHidden(!detail.attention);
        views
            .switch
            .setAccessibilityHelp(Some(&NSString::from_str(&detail.text)));
        views.mute.show(state.mute, Some("Muted"));
        views.bypass.show(state.bypass, Some("Bypassed"));

        if *ivars.presets.borrow() != state.presets {
            self.list_presets(&state.presets);
        }
        for (row, preset) in views.rows.borrow().iter().zip(&state.presets) {
            row.show(Some(&preset.id) == state.preset.as_ref(), None);
        }
        self.lay_out(detail.attention);
    }

    fn list_presets(&self, presets: &[Preset]) {
        let views = self.views();
        for row in views.rows.borrow().iter() {
            row.removeFromSuperview();
        }
        let width = WIDTH - 2.0 * INSET;
        let rows = presets.iter().enumerate().map(|(index, preset)| {
            let row = Button::new(self, Shape::Row, &preset.name, Some("checkmark"));
            unsafe { row.setAction(Some(sel!(selectPreset:))) };
            row.setTag(index as isize);
            row.place(rect(0.0, index as f64 * ROW, width, ROW));
            views.list.addSubview(&row);
            row
        });
        let rows: Vec<_> = rows.collect();
        views
            .list
            .setFrameSize(NSSize::new(width, rows.len() as f64 * ROW));
        views.rows.replace(rows);
        self.ivars().presets.replace(presets.to_vec());
    }

    /// Places everything from the top down, then fits the panel to it, keeping
    /// its top edge under the menu bar.
    fn lay_out(&self, attention: bool) {
        let views = self.views();
        let inner = WIDTH - 2.0 * PAD;
        let row_width = WIDTH - 2.0 * INSET;

        let mut y = 14.0;
        views.mark.setFrame(rect(PAD, y, 18.0, 18.0));
        views.name.setFrame(rect(PAD + 24.0, y, 80.0, 18.0));
        views
            .preset
            .setFrame(rect(PAD + 104.0, y + 1.0, inner - 104.0, 16.0));
        y += 18.0 + 14.0;

        let switch = views.switch.fittingSize();
        let words = inner - switch.width - 12.0;
        views.noise.setFrame(rect(PAD, y, words, 17.0));
        let indent = if attention { 16.0 } else { 0.0 };
        let height = views
            .detail
            .sizeThatFits(NSSize::new(words - indent, f64::MAX))
            .height
            .ceil();
        let detail = rect(PAD + indent, y + 18.0, words - indent, height);
        views.detail.setFrame(detail);
        views.attention.setFrame(rect(PAD, y + 18.0, 14.0, 14.0));
        let text = 18.0 + height;
        views.switch.setFrame(rect(
            WIDTH - PAD - switch.width,
            y + ((text - switch.height) / 2.0).round(),
            switch.width,
            switch.height,
        ));
        y += text + 14.0;

        let pill = (inner - 8.0) / 2.0;
        views.mute.place(rect(PAD, y, pill, PILL));
        views.bypass.place(rect(PAD + pill + 8.0, y, pill, PILL));
        y += PILL + 14.0;

        views.input.setFrame(rect(PAD, y, 40.0, 14.0));
        views
            .level
            .setFrame(rect(PAD + 44.0, y + 4.0, inner - 44.0, 6.0));
        y += 14.0 + 13.0;

        views.lines[0].setFrame(rect(PAD, y, inner, 1.0));
        y += 1.0 + 10.0;
        views.heading.setFrame(rect(PAD, y, inner, 14.0));
        y += 14.0 + 4.0;
        let rows = views.rows.borrow().len().min(ROWS_SHOWN) as f64;
        views.scroll.setFrame(rect(INSET, y, row_width, rows * ROW));
        y += rows * ROW + 6.0;

        views.lines[1].setFrame(rect(PAD, y, inner, 1.0));
        y += 1.0 + 6.0;
        views.open.place(rect(INSET, y, row_width, ROW));
        y += ROW;
        views.quit.place(rect(INSET, y, row_width, ROW));
        y += ROW + INSET;

        let old = self.frame();
        if old.size.height != y {
            let bottom = old.origin.y + old.size.height - y;
            self.setFrame_display(rect(old.origin.x, bottom, WIDTH, y), true);
        }
        self.recalculateKeyViewLoop();
    }
}

impl Views {
    fn new(panel: &Panel, mtm: MainThreadMarker) -> Self {
        let regular = unsafe { NSFontWeightRegular };
        let semibold = unsafe { NSFontWeightSemibold };
        let content = Flipped::new(rect(0.0, 0.0, WIDTH, WIDTH), mtm);
        content.setAutoresizingMask(FILL);

        let mark = NSImageView::new(mtm);
        let drawing = include_bytes!("../../brand/kit/tray/tray-black-44.png");
        let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(drawing));
        if let Some(image) = image {
            image.setSize(NSSize::new(18.0, 18.0));
            image.setTemplate(true);
            mark.setImage(Some(&image));
        }
        mark.setContentTintColor(Some(&NSColor::labelColor()));
        mark.setAccessibilityElement(false);

        let preset = label("", 12.0, regular, mtm);
        preset.setAlignment(NSTextAlignment::Right);
        let detail = NSTextField::wrappingLabelWithString(&NSString::new(), mtm);
        detail.setFont(Some(&NSFont::systemFontOfSize_weight(11.0, regular)));
        detail.setSelectable(false);
        let attention = symbol("exclamationmark.triangle.fill", 11.0, mtm);
        attention.setAccessibilityLabel(Some(&NSString::from_str("Needs attention")));
        attention.setAccessibilityElement(true);

        let switch = Switch::new(mtm);
        switch.setAccessibilityLabel(Some(&NSString::from_str("Noise cancelling")));
        let mute = Button::new(panel, Shape::Pill, "Mute", Some("mic.slash.fill"));
        let bypass = Button::new(panel, Shape::Pill, "Bypass", Some("waveform"));
        let open = Button::new(panel, Shape::Row, "Open Hushy", None);
        let quit = Button::new(panel, Shape::Row, "Quit Hushy", None);
        let actions: [(&NSControl, Sel); 5] = [
            (&switch, sel!(switchNoise:)),
            (&mute, sel!(switchMute:)),
            (&bypass, sel!(switchBypass:)),
            (&open, sel!(openHushy:)),
            (&quit, sel!(quitHushy:)),
        ];
        for (control, action) in actions {
            // The panel outlives its controls, which do not keep it alive.
            unsafe {
                control.setTarget(Some(panel));
                control.setAction(Some(action));
            }
        }

        let line = || {
            let line = NSBox::new(mtm);
            line.setBoxType(NSBoxType::Separator);
            line
        };
        let list = Flipped::new(rect(0.0, 0.0, WIDTH, ROW), mtm);
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setContentInsets(NSEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        scroll.setDocumentView(Some(&list));

        let views = Self {
            mark,
            name: label("Hushy", 13.0, semibold, mtm),
            preset,
            noise: label("Noise cancelling", 13.0, regular, mtm),
            attention,
            detail,
            switch,
            mute,
            bypass,
            input: label("Input", 11.0, regular, mtm),
            level: Level::new(mtm),
            lines: [line(), line()],
            heading: label("Presets", 11.0, semibold, mtm),
            scroll,
            list,
            rows: RefCell::default(),
            open,
            quit,
            content,
        };
        let all: [&NSView; 17] = [
            &views.mark,
            &views.name,
            &views.preset,
            &views.noise,
            &views.attention,
            &views.detail,
            &views.switch,
            &views.mute,
            &views.bypass,
            &views.input,
            &views.level,
            &views.lines[0],
            &views.heading,
            &views.scroll,
            &views.lines[1],
            &views.open,
            &views.quit,
        ];
        for view in all {
            views.content.addSubview(view);
        }
        views
    }

    fn buttons(&self) -> Vec<Retained<Button>> {
        let rows = self.rows.borrow();
        [&self.mute, &self.bypass, &self.open, &self.quit]
            .into_iter()
            .chain(rows.iter())
            .cloned()
            .collect()
    }
}

/// What lies behind the controls. One sheet of glass and nothing glass on it:
/// Liquid Glass is the layer that floats, and it does not sample itself.
fn backdrop(content: &NSView, mtm: MainThreadMarker) -> Retained<NSView> {
    // The class is new in macOS 26.
    let sheet: Retained<NSView> = if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(RADIUS);
        glass.setContentView(Some(content));
        glass.into_super()
    } else {
        let material = NSVisualEffectView::new(mtm);
        material.setMaterial(NSVisualEffectMaterial::Menu);
        material.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        material.setState(NSVisualEffectState::Active);
        material.setFrame(content.frame());
        material.addSubview(content);
        material.into_super()
    };
    // Rounds the material, and cuts off the shadow light glass draws around itself:
    // the panel has one already, and the two overlap at the corners.
    let holder = Flipped::new(content.frame(), mtm);
    holder.setWantsLayer(true);
    if let Some(layer) = holder.layer() {
        layer.setCornerRadius(RADIUS);
        layer.setMasksToBounds(true);
    }
    sheet.setFrame(holder.bounds());
    sheet.setAutoresizingMask(FILL);
    holder.addSubview(&sheet);
    holder.into_super()
}

define_class!(
    /// Counts `y` from the top, as the layout does.
    #[unsafe(super(NSView))]
    #[name = "HushyTrayView"]
    struct Flipped;

    impl Flipped {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Flipped {
    fn new(frame: NSRect, mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }
}

define_class!(
    /// The system's switch, reached with Tab whatever System Settings says.
    #[unsafe(super(NSSwitch))]
    #[name = "HushyTraySwitch"]
    struct Switch;

    impl Switch {
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }
    }
);

impl Switch {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![Self::alloc(mtm), init] }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// A capsule with a symbol and a word in the middle. Inverted while on.
    Pill,
    /// A line of the panel, as in a menu, lit under the pointer. Its symbol, on
    /// the right, shows while it is on.
    Row,
}

struct ButtonIvars {
    shape: Shape,
    /// Its word while off.
    title: Retained<NSString>,
    label: Retained<NSTextField>,
    symbol: Option<Retained<NSImageView>>,
    hovered: Cell<bool>,
}

define_class!(
    /// A button that draws its own background, without color and the same on every
    /// macOS. The rest, from the keys to VoiceOver, is the system's button.
    #[unsafe(super(NSButton))]
    #[name = "HushyTrayButton"]
    #[ivars = ButtonIvars]
    struct Button;

    impl Button {
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            self.scroll_into_view();
            unsafe { msg_send![super(self), becomeFirstResponder] }
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let pill = self.ivars().shape == Shape::Pill;
            let strength = match (pill, self.isHighlighted(), self.ivars().hovered.get()) {
                (true, ..) if self.is_on() => 1.0,
                (true, true, _) => 0.24,
                (true, _, true) => 0.16,
                (true, ..) => 0.1,
                (false, true, _) => 0.18,
                (false, _, true) => 0.1,
                (false, ..) => return,
            };
            let color = NSColor::labelColor();
            // Fully on keeps the color of the text, which is not quite opaque.
            if strength < 1.0 {
                color.colorWithAlphaComponent(strength).set();
            } else {
                color.set();
            }
            self.outline().fill();
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            let NSRect { origin, size } = self.bounds();
            match self.ivars().shape {
                Shape::Pill => self.outline().fill(),
                // Inside the row, or the edge of the list would cut the ring off.
                Shape::Row => rounded(
                    rect(
                        origin.x + RING,
                        origin.y + RING,
                        size.width - 2.0 * RING,
                        size.height - 2.0 * RING,
                    ),
                    RADIUS - INSET - RING,
                )
                .fill(),
            }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            self.bounds()
        }

        // The label and the symbol are part of the button.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> =
                unsafe { msg_send![super(self), hitTest: point] };
            let button = || self.retain().into_super().into_super().into_super();
            hit.map(|_| button())
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _: &NSEvent) {
            self.hover(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _: &NSEvent) {
            self.hover(false);
        }
    }
);

impl Button {
    fn new(panel: &Panel, shape: Shape, title: &str, icon: Option<&str>) -> Retained<Self> {
        let mtm = panel.mtm();
        let size = if shape == Shape::Pill { 12.0 } else { 13.0 };
        let label = label(title, size, unsafe { NSFontWeightRegular }, mtm);
        let symbol = icon.map(|name| symbol(name, 12.0, mtm));
        let this = Self::alloc(mtm).set_ivars(ButtonIvars {
            shape,
            title: NSString::from_str(title),
            label,
            symbol,
            hovered: Cell::new(false),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setTitle(&NSString::new());
        this.setBordered(false);
        this.setButtonType(if icon.is_some() {
            NSButtonType::PushOnPushOff
        } else {
            NSButtonType::MomentaryPushIn
        });
        this.setAccessibilityLabel(Some(&this.ivars().title));
        // The button says it all.
        this.ivars().label.setAccessibilityElement(false);
        this.addSubview(&this.ivars().label);
        if let Some(symbol) = &this.ivars().symbol {
            symbol.setAccessibilityElement(false);
            this.addSubview(symbol);
        }
        let hover = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&this),
                None,
            )
        };
        this.addTrackingArea(&hover);
        unsafe { this.setTarget(Some(panel)) };
        this
    }

    fn is_on(&self) -> bool {
        self.state() == NSControlStateValueOn
    }

    /// Matters only for a row of a long list of presets.
    fn scroll_into_view(&self) {
        self.scrollRectToVisible(self.bounds());
    }

    fn hover(&self, hovered: bool) {
        self.ivars().hovered.set(hovered);
        self.redraw();
    }

    fn outline(&self) -> Retained<NSBezierPath> {
        let bounds = self.bounds();
        let radius = match self.ivars().shape {
            Shape::Pill => bounds.size.height / 2.0,
            Shape::Row => RADIUS - INSET,
        };
        rounded(bounds, radius)
    }

    /// Shows whether it is on; `pressed` is its word while on, if it has another.
    fn show(&self, on: bool, pressed: Option<&str>) {
        let ivars = self.ivars();
        self.setState(on_off(on));
        match pressed {
            Some(word) if on => set_text(&ivars.label, word),
            _ => ivars.label.setStringValue(&ivars.title),
        }
        let color = if on && ivars.shape == Shape::Pill {
            NSColor::textBackgroundColor()
        } else {
            NSColor::labelColor()
        };
        ivars.label.setTextColor(Some(&color));
        if let Some(symbol) = &ivars.symbol {
            symbol.setContentTintColor(Some(&color));
            symbol.setHidden(!on && ivars.shape == Shape::Row);
        }
        self.place(self.frame());
        self.redraw();
    }

    fn redraw(&self) {
        // Of the view: the control's own method of this name is deprecated.
        NSView::setNeedsDisplay(self, true);
    }

    fn place(&self, frame: NSRect) {
        self.setFrame(frame);
        let ivars = self.ivars();
        let (width, height) = (frame.size.width, frame.size.height);
        let words = ivars.label.fittingSize();
        let text_y = ((height - words.height) / 2.0).round();
        const ICON: f64 = 16.0;
        let icon_y = (height - ICON) / 2.0;
        let (text_x, text_width, icon_x) = match ivars.shape {
            Shape::Pill => {
                let start = ((width - ICON - 5.0 - words.width) / 2.0).round();
                (start + ICON + 5.0, words.width, start)
            }
            Shape::Row => {
                let start = PAD - INSET;
                let end = width - start - ICON;
                (start, end - start - 6.0, end)
            }
        };
        ivars
            .label
            .setFrame(rect(text_x, text_y, text_width, words.height));
        if let Some(symbol) = &ivars.symbol {
            symbol.setFrame(rect(icon_x, icon_y, ICON, ICON));
        }
    }
}

struct LevelIvars {
    shown: Cell<f32>,
    at: Cell<Instant>,
    words: RefCell<String>,
}

define_class!(
    /// The input level, a bar in the color of the text.
    #[unsafe(super(NSView))]
    #[name = "HushyTrayLevel"]
    #[ivars = LevelIvars]
    struct Level;

    impl Level {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let bounds = self.bounds();
            let radius = bounds.size.height / 2.0;
            let color = NSColor::labelColor();
            let track = rounded(bounds, radius);
            color.colorWithAlphaComponent(0.12).set();
            track.fill();
            let full = panel::fullness(self.ivars().shown.get());
            if full > 0.0 {
                // Round at both ends, and cut off by the track while it is short.
                track.addClip();
                let height = bounds.size.height;
                let width = (bounds.size.width * full).max(height);
                color.set();
                rounded(rect(0.0, 0.0, width, height), radius).fill();
            }
        }
    }
);

impl Level {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(LevelIvars {
            shown: Cell::new(panel::SILENCE),
            at: Cell::new(Instant::now()),
            words: RefCell::default(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.setAccessibilityElement(true);
        this.setAccessibilityRole(Some(unsafe { NSAccessibilityLevelIndicatorRole }));
        this.setAccessibilityLabel(Some(&NSString::from_str("Input level")));
        this
    }

    /// Shows a new reading, or `None` while no audio runs.
    fn show(&self, reading: Option<f32>) {
        let ivars = self.ivars();
        let seconds = ivars.at.replace(Instant::now()).elapsed().as_secs_f32();
        let before = ivars.shown.get();
        let shown = panel::fall(before, reading, seconds);
        ivars.shown.set(shown);
        if panel::fullness(shown) != panel::fullness(before) {
            self.setNeedsDisplay(true);
        }
        let words = panel::level_words(reading.is_some(), shown);
        if *ivars.words.borrow() != words {
            unsafe { self.setAccessibilityValue(Some(&NSString::from_str(&words))) };
            ivars.words.replace(words);
        }
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn area(rect: NSRect) -> Area {
    Area {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn rounded(rect: NSRect, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius)
}

fn on_off(on: bool) -> NSControlStateValue {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

fn set_text(label: &NSTextField, text: &str) {
    label.setStringValue(&NSString::from_str(text));
}

/// One line of text, cut short with an ellipsis where it does not fit.
fn label(
    text: &str,
    size: f64,
    weight: NSFontWeight,
    mtm: MainThreadMarker,
) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label
}

fn symbol(name: &str, size: f64, mtm: MainThreadMarker) -> Retained<NSImageView> {
    let view = NSImageView::new(mtm);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    );
    view.setImage(image.as_deref());
    view.setSymbolConfiguration(Some(
        &NSImageSymbolConfiguration::configurationWithPointSize_weight(size, unsafe {
            NSFontWeightMedium
        }),
    ));
    view.setContentTintColor(Some(&NSColor::labelColor()));
    view
}
