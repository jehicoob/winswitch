//! Panel flotante del selector: una rejilla de ventanas (icono de la app + título).

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSBackingStoreType, NSBox,
    NSBoxType, NSColor, NSEvent, NSFont, NSImageScaling, NSImageView, NSLineBreakMode, NSPanel,
    NSPopUpMenuWindowLevel, NSScreen, NSTextAlignment, NSTextField, NSTitlePosition, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::windows::WindowInfo;

const ITEM_W: f64 = 150.0;
const ITEM_H: f64 = 124.0;
const ICON: f64 = 72.0;
const GAP: f64 = 8.0;
const PAD: f64 = 16.0;
const LABEL_H: f64 = 34.0;

pub struct SwitcherPanel {
    panel: Retained<NSPanel>,
    items: Vec<Retained<NSBox>>,
    columns: usize,
    mtm: MainThreadMarker,
}

impl SwitcherPanel {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: el panel lo retiene este struct; no debe liberarse al cerrarse.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setFloatingPanel(true);
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setHidesOnDeactivate(false);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        // SAFETY: constante de nombre de apariencia del sistema.
        if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }) {
            panel.setAppearance(Some(&dark));
        }
        Self {
            panel,
            items: Vec::new(),
            columns: 1,
            mtm,
        }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn show(&mut self, windows: &[WindowInfo], selected: usize) {
        let mtm = self.mtm;
        let screen = screen_under_mouse(mtm);
        let visible = screen
            .as_ref()
            .map(|s| s.visibleFrame())
            .unwrap_or(NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(1440.0, 900.0),
            ));

        let n = windows.len();
        let max_columns = (((visible.size.width * 0.9) - 2.0 * PAD + GAP) / (ITEM_W + GAP)).floor();
        self.columns = (max_columns.max(1.0) as usize).min(n.max(1));
        let rows = n.div_ceil(self.columns).max(1);
        let size = NSSize::new(
            2.0 * PAD + self.columns as f64 * ITEM_W + (self.columns as f64 - 1.0) * GAP,
            2.0 * PAD + rows as f64 * ITEM_H + (rows as f64 - 1.0) * GAP,
        );

        let background = NSVisualEffectView::initWithFrame(
            NSVisualEffectView::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
        );
        background.setMaterial(NSVisualEffectMaterial::HUDWindow);
        background.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        background.setState(NSVisualEffectState::Active);
        background.setWantsLayer(true);
        if let Some(layer) = background.layer() {
            layer.setCornerRadius(16.0);
            layer.setMasksToBounds(true);
        }

        self.items = windows
            .iter()
            .enumerate()
            .map(|(i, window)| {
                let (col, row) = (i % self.columns, i / self.columns);
                let origin = NSPoint::new(
                    PAD + col as f64 * (ITEM_W + GAP),
                    size.height - PAD - (row as f64 + 1.0) * ITEM_H - row as f64 * GAP,
                );
                let item = make_item(window, origin, mtm);
                background.addSubview(&item);
                item
            })
            .collect();

        self.panel.setContentView(Some(&background));
        let origin = NSPoint::new(
            visible.origin.x + (visible.size.width - size.width) / 2.0,
            visible.origin.y + (visible.size.height - size.height) / 2.0,
        );
        self.panel.setFrame_display(NSRect::new(origin, size), true);
        self.select(selected);
        self.panel.orderFrontRegardless();
    }

    pub fn select(&self, index: usize) {
        let highlight = NSColor::colorWithWhite_alpha(1.0, 0.18);
        let clear = NSColor::clearColor();
        for (i, item) in self.items.iter().enumerate() {
            item.setFillColor(if i == index { &highlight } else { &clear });
        }
    }

    pub fn hide(&mut self) {
        self.panel.orderOut(None);
        self.panel.setContentView(None);
        self.items.clear();
    }
}

fn make_item(window: &WindowInfo, origin: NSPoint, mtm: MainThreadMarker) -> Retained<NSBox> {
    let frame = NSRect::new(origin, NSSize::new(ITEM_W, ITEM_H));
    let item = NSBox::initWithFrame(NSBox::alloc(mtm), frame);
    item.setBoxType(NSBoxType::Custom);
    item.setTitlePosition(NSTitlePosition::NoTitle);
    item.setBorderWidth(0.0);
    item.setCornerRadius(10.0);
    item.setContentViewMargins(NSSize::new(0.0, 0.0));
    item.setFillColor(&NSColor::clearColor());

    let content = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), frame.size),
    );

    if let Some(icon) = &window.icon {
        let image = NSImageView::imageViewWithImage(icon, mtm);
        image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        image.setFrame(NSRect::new(
            NSPoint::new((ITEM_W - ICON) / 2.0, ITEM_H - ICON - 8.0),
            NSSize::new(ICON, ICON),
        ));
        if window.minimized {
            image.setAlphaValue(0.45);
        }
        content.addSubview(&image);
    }

    let label = NSTextField::labelWithString(&NSString::from_str(window.label()), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    label.setAlignment(NSTextAlignment::Center);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setMaximumNumberOfLines(2);
    label.setFrame(NSRect::new(
        NSPoint::new(6.0, 6.0),
        NSSize::new(ITEM_W - 12.0, LABEL_H),
    ));
    label.setToolTip(Some(&NSString::from_str(&format!(
        "{} — {}",
        window.app_name, window.title
    ))));
    content.addSubview(&label);

    item.setContentView(Some(&content));
    item
}

fn screen_under_mouse(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let mouse = NSEvent::mouseLocation();
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| {
            let f = screen.frame();
            mouse.x >= f.origin.x
                && mouse.x <= f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y <= f.origin.y + f.size.height
        })
        .or_else(|| NSScreen::mainScreen(mtm))
}
