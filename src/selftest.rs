//! Dibuja el panel y los ajustes con ventanas inventadas, sin permisos ni tocar el
//! teclado: no instala el event tap ni desactiva el Cmd+Tab de macOS. La lanza
//! `scripts/selftest.sh`; las releases no llevan este código.

use std::path::{Path, PathBuf};

use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage,
    NSImageNameApplicationIcon, NSWindow,
};
use objc2_foundation::{NSDate, NSDictionary, NSRunLoop, NSString};

use crate::settings::{self, Choice, Size, Theme};
use crate::ui::SwitcherPanel;
use crate::windows::WindowInfo;
use crate::{preferences, strings, thumbnails};

/// `true` si se ha pedido la prueba (variable `WINSWITCH_SELFTEST` con la carpeta de salida).
pub fn run(app: &NSApplication, mtm: MainThreadMarker) -> bool {
    let Some(folder) = std::env::var_os("WINSWITCH_SELFTEST").map(PathBuf::from) else {
        return false;
    };
    app.finishLaunching();
    println!("idioma {:?}", strings::lang());
    // SAFETY: constante del sistema.
    let icon = NSImage::imageNamed(unsafe { NSImageNameApplicationIcon });
    let windows = |count: u32| -> Vec<WindowInfo> {
        (0..count)
            .map(|i| {
                let title = format!("Ventana {}", i + 1);
                WindowInfo::sample(u32::MAX - i, &title, i % 9 == 8, icon.clone())
            })
            .collect()
    };

    let cases = [
        ("pocas-oscuro", 5, 1, Theme::Dark, Size::Medium),
        ("pocas-claro", 5, 1, Theme::Light, Size::Medium),
        ("muchas-final", 90, 88, Theme::Dark, Size::Medium),
        ("pequenas", 20, 7, Theme::Dark, Size::Small),
        ("grandes", 6, 2, Theme::Dark, Size::Large),
    ];
    for (name, count, selected, theme, size) in cases {
        theme.save();
        size.save();
        let mut panel = SwitcherPanel::new(mtm);
        panel.show(&windows(count), 1);
        spin(0.6);
        panel.select(selected, true);
        spin(0.7);
        let frame = panel.window().frame();
        let screen = panel.window().screen().map(|s| s.visibleFrame());
        let fits = screen.is_some_and(|s| {
            frame.size.width <= s.size.width && frame.size.height <= s.size.height
        });
        println!(
            "{} el panel «{name}» cabe en la pantalla",
            if fits { "OK  " } else { "FALLA" }
        );
        snapshot(panel.window(), &folder, name);
        panel.hide();
        spin(0.3);
    }

    demo(&folder, mtm);

    settings::set_excluded_apps(&["com.apple.finder".to_owned(), "com.ejemplo.nada".to_owned()]);
    let window = preferences::show(mtm);
    spin(0.5);
    snapshot(&window, &folder, "ajustes");
    true
}

/// Captura para el README, si se pasa `WINSWITCH_SELFTEST_DEMO` con una carpeta de
/// `Título.png` (miniatura) y `Título.icns` (icono), en orden alfabético.
fn demo(folder: &Path, mtm: MainThreadMarker) {
    let Some(source) = std::env::var_os("WINSWITCH_SELFTEST_DEMO").map(PathBuf::from) else {
        return;
    };
    let load = |path: &Path| {
        let path = NSString::from_str(&path.to_string_lossy());
        NSImage::initWithContentsOfFile(NSImage::alloc(), &path)
    };
    let mut images: Vec<PathBuf> = std::fs::read_dir(source)
        .expect("la carpeta de la demo existe")
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|kind| kind == "png"))
        .collect();
    images.sort();
    let mut windows = Vec::new();
    for (id, path) in (1_u32..).zip(&images) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        // «1 Título»: el número solo ordena.
        let title = name.split_once(' ').map_or(&*name, |(_, title)| title);
        let icon = load(&path.with_extension("icns"));
        windows.push(WindowInfo::sample(u32::MAX - id, title, false, icon));
        if let Some(image) = load(path) {
            thumbnails::preload(u32::MAX - id, image);
        }
    }
    Theme::Dark.save();
    Size::Medium.save();
    let mut panel = SwitcherPanel::new(mtm);
    panel.show(&windows, 1);
    spin(0.8);
    snapshot(panel.window(), folder, "readme");
    panel.hide();
}

fn spin(seconds: f64) {
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(seconds));
}

fn snapshot(window: &NSWindow, folder: &Path, name: &str) {
    // SAFETY: la vista que contiene a la del contenido dibuja también la barra de título.
    let frame = window
        .contentView()
        .and_then(|view| unsafe { view.superview() }.or(Some(view)));
    let Some(frame) = frame else { return };
    let bounds = frame.bounds();
    // Al doble de su tamaño, para que se vea nítida en pantallas Retina.
    // SAFETY: sin memoria propia (nulo), AppKit reserva la del mapa de bits.
    let image = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            bounds.size.width as isize * 2,
            bounds.size.height as isize * 2,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )
    };
    let Some(image) = image else { return };
    image.setSize(bounds.size);
    frame.cacheDisplayInRect_toBitmapImageRep(bounds, &image);
    // SAFETY: diccionario de propiedades vacío.
    let png = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    if let Some(png) = png {
        let _ = std::fs::write(folder.join(format!("{name}.png")), png.to_vec());
    }
}
