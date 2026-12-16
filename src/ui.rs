//! Panel flotante del selector: una rejilla de ventanas con cabecera (icono + título)
//! y previsualización. Sin miniatura disponible, muestra el icono grande de la app.
//!
//! Movimiento inspirado en Liquid Glass: el panel aparece con un resorte (escala + fundido),
//! la selección es una «lente» que se desliza con resorte y se deforma levemente al moverse,
//! y las miniaturas entran con un fundido cruzado. En macOS 26+ el fondo usa
//! `NSGlassEffectView`; en versiones anteriores, el material HUD de `NSVisualEffectView`.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameDarkAqua, NSBackingStoreType, NSColor, NSEvent, NSFont, NSGlassEffectView,
    NSImage, NSImageScaling, NSImageView, NSLineBreakMode, NSPanel, NSPopUpMenuWindowLevel,
    NSResponder, NSScreen, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString, NSValue};
use objc2_quartz_core::{
    CALayer, CAMediaTiming, CASpringAnimation, CATransform3D, CATransform3DIdentity, CATransition,
    NSValueCATransform3DAdditions, kCATransitionFade,
};

use crate::input::Command;
use crate::switcher;
use crate::thumbnails;
use crate::windows::WindowInfo;

const ITEM_W: f64 = 236.0;
const ITEM_H: f64 = 178.0;
const HEADER_H: f64 = 28.0;
const HEADER_ICON: f64 = 18.0;
const INSET: f64 = 8.0;
const FALLBACK_ICON: f64 = 64.0;
const GAP: f64 = 8.0;
const PAD: f64 = 16.0;
const PANEL_RADIUS: f64 = 22.0;
const LENS_RADIUS: f64 = 12.0;

/// Escala inicial del panel al aparecer (crece hasta 1 con resorte).
const APPEAR_SCALE: f64 = 0.92;
const APPEAR_FADE: f64 = 0.16;
const DISMISS_FADE: f64 = 0.12;
const THUMBNAIL_FADE: f64 = 0.22;

thread_local! {
    /// Posición del ratón al mostrar el panel: si no se ha movido, se ignora el «hover»
    /// para que el panel no cambie la selección solo por aparecer bajo el puntero.
    static SHOWN_AT: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
}

define_class!(
    // SAFETY: NSView admite subclases; no implementamos Drop y el ivar es un `Cell<usize>`.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "WinswitchItemView"]
    #[ivars = Cell<usize>]
    struct ItemView;

    impl ItemView {
        // SAFETY: firma de `- (BOOL)acceptsFirstMouse:(NSEvent *)event`.
        // El panel no activa la app, así que el primer clic debe llegar a la vista.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // SAFETY: firma de `- (NSView *)hitTest:(NSPoint)point`; devolvemos `self` o nil.
        // Toda el área del elemento responde al clic, también sobre la miniatura o el título.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if contains(self.frame(), point) {
                (self as *const Self).cast::<NSView>().cast_mut()
            } else {
                std::ptr::null_mut()
            }
        }

        // SAFETY: firma de `- (void)mouseDown:(NSEvent *)event`.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            switcher::dispatch(Command::Click(self.ivars().get()));
        }

        // SAFETY: firma de `- (void)mouseEntered:(NSEvent *)event`.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            let mouse = NSEvent::mouseLocation();
            if SHOWN_AT.get() == Some((mouse.x, mouse.y)) {
                return;
            }
            SHOWN_AT.set(None);
            switcher::dispatch(Command::Hover(self.ivars().get()));
        }
    }
);

impl ItemView {
    fn new(index: usize, frame: NSRect, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(index));
        // SAFETY: `initWithFrame:` es el inicializador designado de NSView.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = view.as_ref();
        // SAFETY: el dueño es la propia vista, que retiene el área; sin userInfo.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        view
    }
}

struct Item {
    view: Retained<ItemView>,
    preview: Retained<NSImageView>,
    fallback: Option<Retained<NSImageView>>,
}

impl Item {
    fn set_thumbnail(&self, image: &NSImage, animated: bool) {
        if animated && let Some(layer) = self.view.layer() {
            // Fundido cruzado del icono provisional a la miniatura.
            let fade = CATransition::new();
            // SAFETY: constante del sistema.
            fade.setType(unsafe { kCATransitionFade });
            fade.setDuration(THUMBNAIL_FADE);
            layer.addAnimation_forKey(&fade, Some(&NSString::from_str("thumbnail")));
        }
        self.preview.setImage(Some(image));
        if let Some(fallback) = &self.fallback {
            fallback.setHidden(true);
        }
    }
}

pub struct SwitcherPanel {
    panel: Retained<NSPanel>,
    items: Vec<Item>,
    lens: Option<Retained<NSView>>,
    columns: usize,
    /// Aumenta en cada show/hide: el fundido de salida solo retira el panel si sigue vigente.
    generation: Rc<Cell<u64>>,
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
        // Muestra títulos y miniaturas de otras ventanas: que no salga al compartir pantalla.
        panel.setSharingType(NSWindowSharingType::None);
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
            lens: None,
            columns: 1,
            generation: Rc::new(Cell::new(0)),
            mtm,
        }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn show(&mut self, windows: &[WindowInfo], selected: usize) {
        let mtm = self.mtm;
        self.generation.set(self.generation.get() + 1);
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
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), size);

        let container = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        let root = make_background(&container, bounds, mtm);

        let lens = make_lens(mtm);
        container.addSubview(&lens);

        self.items = windows
            .iter()
            .enumerate()
            .map(|(i, window)| {
                let (col, row) = (i % self.columns, i / self.columns);
                let origin = NSPoint::new(
                    PAD + col as f64 * (ITEM_W + GAP),
                    size.height - PAD - (row as f64 + 1.0) * ITEM_H - row as f64 * GAP,
                );
                let item = make_item(i, window, origin, mtm);
                container.addSubview(&item.view);
                if let Some(image) = thumbnails::cached(window.id) {
                    item.set_thumbnail(&image, false);
                }
                item
            })
            .collect();
        self.lens = Some(lens);

        self.panel.setContentView(Some(&root));
        let origin = NSPoint::new(
            visible.origin.x + (visible.size.width - size.width) / 2.0,
            visible.origin.y + (visible.size.height - size.height) / 2.0,
        );
        self.panel.setFrame_display(NSRect::new(origin, size), true);
        self.move_lens(selected, false);

        let mouse = NSEvent::mouseLocation();
        SHOWN_AT.set(Some((mouse.x, mouse.y)));
        self.panel.setIgnoresMouseEvents(false);
        self.panel.setAlphaValue(0.0);
        self.panel.orderFrontRegardless();

        // Aparición: el contenido crece con resorte desde el centro mientras el panel funde.
        if let Some(layer) = root.layer() {
            let start = scale_about_center(&layer, APPEAR_SCALE, APPEAR_SCALE);
            add_spring(
                &layer,
                "transform",
                "appear",
                &transform_value(start),
                &transform_value(identity()),
                0.38,
                0.18,
            );
        }
        let panel = self.panel.clone();
        let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit pasa un contexto válido durante el bloque.
            unsafe { context.as_ref() }.setDuration(APPEAR_FADE);
            panel.animator().setAlphaValue(1.0);
        });
        NSAnimationContext::runAnimationGroup(&changes);
    }

    pub fn select(&self, index: usize) {
        self.move_lens(index, true);
    }

    /// Pone la miniatura recién capturada en el elemento `index`, si el panel lo muestra.
    pub fn set_thumbnail(&self, index: usize, image: &NSImage) {
        if let Some(item) = self.items.get(index) {
            item.set_thumbnail(image, true);
        }
    }

    pub fn hide(&mut self) {
        self.generation.set(self.generation.get() + 1);
        let current = self.generation.get();
        self.items.clear();
        self.lens = None;
        SHOWN_AT.set(None);
        self.panel.setIgnoresMouseEvents(true);

        let panel = self.panel.clone();
        let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit pasa un contexto válido durante el bloque.
            unsafe { context.as_ref() }.setDuration(DISMISS_FADE);
            panel.animator().setAlphaValue(0.0);
        });
        let panel = self.panel.clone();
        let generation = Rc::clone(&self.generation);
        let done = RcBlock::new(move || {
            // Si el selector se reabrió durante el fundido, el panel nuevo se queda.
            if generation.get() == current {
                panel.orderOut(None);
                panel.setContentView(None);
            }
        });
        NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
    }

    /// Lleva la lente al elemento `index`. Animada, parte de donde se ve en ese instante
    /// (aunque siga en movimiento), así un Tab rápido redirige la lente sin saltos.
    fn move_lens(&self, index: usize, animated: bool) {
        let (Some(lens), Some(item)) = (&self.lens, self.items.get(index)) else {
            return;
        };
        let target = item.view.frame().origin;
        let current = lens.frame().origin;
        let Some(layer) = lens.layer() else {
            lens.setFrameOrigin(target);
            return;
        };
        let model = layer.position();
        // SAFETY: lectura de la capa de presentación en el hilo principal.
        let from = unsafe { layer.presentationLayer() }
            .map(|p| p.position())
            .unwrap_or(model);
        lens.setFrameOrigin(target);
        let to = CGPoint::new(
            model.x + (target.x - current.x),
            model.y + (target.y - current.y),
        );
        layer.setPosition(to);
        if !animated || (from.x == to.x && from.y == to.y) {
            return;
        }

        // SAFETY: NSValue con un NSPoint para la animación de `position`.
        let (from_value, to_value) =
            unsafe { (NSValue::valueWithPoint(from), NSValue::valueWithPoint(to)) };
        add_spring(
            &layer,
            "position",
            "move",
            &from_value,
            &to_value,
            0.30,
            0.22,
        );

        // Deformación «líquida»: se estira en la dirección del movimiento y se asienta.
        let horizontal = (to.x - from.x).abs() >= (to.y - from.y).abs();
        let (sx, sy) = if horizontal {
            (1.07, 0.94)
        } else {
            (0.95, 1.06)
        };
        add_spring(
            &layer,
            "transform",
            "squash",
            &transform_value(scale_about_center(&layer, sx, sy)),
            &transform_value(identity()),
            0.42,
            0.35,
        );
    }
}

/// Fondo del panel: cristal Liquid Glass en macOS 26+, material HUD en versiones anteriores.
fn make_background(container: &NSView, bounds: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let root: Retained<NSView> = if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mtm), bounds);
        glass.setCornerRadius(PANEL_RADIUS);
        glass.setContentView(Some(container));
        Retained::into_super(glass)
    } else {
        let background = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), bounds);
        background.setMaterial(NSVisualEffectMaterial::HUDWindow);
        background.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        background.setState(NSVisualEffectState::Active);
        background.setWantsLayer(true);
        if let Some(layer) = background.layer() {
            layer.setCornerRadius(PANEL_RADIUS);
            layer.setMasksToBounds(true);
        }
        background.addSubview(container);
        Retained::into_super(background)
    };
    root.setWantsLayer(true);
    root
}

/// Lente de selección: superficie translúcida con borde especular y sombra suave.
fn make_lens(mtm: MainThreadMarker) -> Retained<NSView> {
    let lens = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(ITEM_W, ITEM_H)),
    );
    lens.setWantsLayer(true);
    if let Some(layer) = lens.layer() {
        layer.setCornerRadius(LENS_RADIUS);
        layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.15).CGColor()));
        layer.setBorderWidth(1.0);
        layer.setBorderColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.32).CGColor()));
        layer.setShadowColor(Some(&NSColor::blackColor().CGColor()));
        layer.setShadowOpacity(0.28);
        layer.setShadowRadius(10.0);
        layer.setShadowOffset(CGSize::new(0.0, -3.0));
    }
    lens
}

fn make_item(index: usize, window: &WindowInfo, origin: NSPoint, mtm: MainThreadMarker) -> Item {
    let frame = NSRect::new(origin, NSSize::new(ITEM_W, ITEM_H));
    let view = ItemView::new(index, frame, mtm);
    view.setWantsLayer(true);
    view.setToolTip(Some(&NSString::from_str(&format!(
        "{} — {}",
        window.app_name, window.title
    ))));
    let alpha = if window.minimized { 0.45 } else { 1.0 };

    // Cabecera: icono pequeño de la app + título de la ventana.
    let mut label_x = INSET;
    if let Some(icon) = &window.icon {
        let image = image_view(
            icon,
            NSRect::new(
                NSPoint::new(
                    INSET + 2.0,
                    ITEM_H - HEADER_H + (HEADER_H - HEADER_ICON) / 2.0,
                ),
                NSSize::new(HEADER_ICON, HEADER_ICON),
            ),
            mtm,
        );
        view.addSubview(&image);
        label_x += HEADER_ICON + 8.0;
    }
    let label = NSTextField::labelWithString(&NSString::from_str(window.label()), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label.setMaximumNumberOfLines(1);
    label.setFrame(NSRect::new(
        NSPoint::new(label_x, ITEM_H - HEADER_H + 5.0),
        NSSize::new(ITEM_W - label_x - INSET, 18.0),
    ));
    view.addSubview(&label);

    // Zona de previsualización: la miniatura cuando llega; mientras tanto, el icono grande.
    let preview_area = NSRect::new(
        NSPoint::new(INSET, INSET),
        NSSize::new(ITEM_W - 2.0 * INSET, ITEM_H - HEADER_H - INSET - 4.0),
    );
    let preview = NSImageView::initWithFrame(NSImageView::alloc(mtm), preview_area);
    preview.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    preview.setAlphaValue(alpha);
    preview.setWantsLayer(true);
    if let Some(layer) = preview.layer() {
        layer.setCornerRadius(6.0);
        layer.setMasksToBounds(true);
    }
    view.addSubview(&preview);

    let fallback = window.icon.as_ref().map(|icon| {
        let icon_view = image_view(
            icon,
            NSRect::new(
                NSPoint::new(
                    preview_area.origin.x + (preview_area.size.width - FALLBACK_ICON) / 2.0,
                    preview_area.origin.y + (preview_area.size.height - FALLBACK_ICON) / 2.0,
                ),
                NSSize::new(FALLBACK_ICON, FALLBACK_ICON),
            ),
            mtm,
        );
        icon_view.setAlphaValue(alpha);
        view.addSubview(&icon_view);
        icon_view
    });

    Item {
        view,
        preview,
        fallback,
    }
}

/// Añade una animación de resorte (perceptual, como las de SwiftUI) sobre `key_path`.
fn add_spring(
    layer: &CALayer,
    key_path: &str,
    key: &str,
    from: &NSValue,
    to: &NSValue,
    duration: f64,
    bounce: f64,
) {
    let spring = CASpringAnimation::initWithPerceptualDuration_bounce(
        CASpringAnimation::alloc(),
        duration,
        bounce,
    );
    spring.setKeyPath(Some(&NSString::from_str(key_path)));
    let (from, to): (&AnyObject, &AnyObject) = (from.as_ref(), to.as_ref());
    // SAFETY: los valores son NSValue del tipo que espera la propiedad animada.
    unsafe {
        spring.setFromValue(Some(from));
        spring.setToValue(Some(to));
    }
    spring.setDuration(spring.settlingDuration());
    layer.addAnimation_forKey(&spring, Some(&NSString::from_str(key)));
}

fn identity() -> CATransform3D {
    // SAFETY: constante del sistema.
    unsafe { CATransform3DIdentity }
}

/// Escala respecto al centro de la capa, sea cual sea su `anchorPoint`.
fn scale_about_center(layer: &CALayer, sx: f64, sy: f64) -> CATransform3D {
    let bounds = layer.bounds();
    let anchor = layer.anchorPoint();
    let dx = (0.5 - anchor.x) * bounds.size.width;
    let dy = (0.5 - anchor.y) * bounds.size.height;
    CATransform3D::new_translation(-dx, -dy, 0.0)
        .concat(CATransform3D::new_scale(sx, sy, 1.0))
        .concat(CATransform3D::new_translation(dx, dy, 0.0))
}

fn transform_value(transform: CATransform3D) -> Retained<NSValue> {
    // SAFETY: empaqueta un CATransform3D por valor.
    unsafe { NSValue::valueWithCATransform3D(transform) }
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.x <= rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y <= rect.origin.y + rect.size.height
}

fn image_view(image: &NSImage, frame: NSRect, mtm: MainThreadMarker) -> Retained<NSImageView> {
    let view = NSImageView::imageViewWithImage(image, mtm);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setFrame(frame);
    view
}

fn screen_under_mouse(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let mouse = NSEvent::mouseLocation();
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| contains(screen.frame(), mouse))
        .or_else(|| NSScreen::mainScreen(mtm))
}

#[cfg(test)]
mod tests {
    use objc2::ClassType;

    use super::*;

    /// Registrar la clase valida (en debug) las firmas de los métodos sobrescritos.
    #[test]
    fn item_view_class_registers() {
        assert_eq!(ItemView::class().name().to_str(), Ok("WinswitchItemView"));
    }

    #[test]
    fn contains_includes_edges() {
        let rect = NSRect::new(NSPoint::new(10.0, 10.0), NSSize::new(5.0, 5.0));
        assert!(contains(rect, NSPoint::new(10.0, 15.0)));
        assert!(!contains(rect, NSPoint::new(9.9, 12.0)));
    }
}
