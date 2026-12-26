#![windows_subsystem = "windows"]
//! PoP Music para PC.
use eframe::egui::{IconData, ViewportBuilder, pos2, vec2};
use popmusic::{START, store, ui::App};

fn main() -> eframe::Result {
    std::sync::LazyLock::force(&START);
    let title = "PoP Music";
    #[cfg(windows)]
    if std::env::var_os("POPMUSIC_DATA").is_none() && !popmusic::win::single(title) {
        return Ok(());
    }
    #[cfg(windows)]
    popmusic::win::boost();
    let (g, max): ([f32; 4], bool) = store::load("window.json").unwrap_or(([0.0; 4], false));
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).unwrap().resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8();
    let mut v = ViewportBuilder::default()
        .with_title(title)
        .with_app_id("com.popmusic.pc")
        .with_icon(IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() })
        .with_decorations(false)
        .with_transparent(true)
        .with_min_inner_size(vec2(760.0, 540.0))
        .with_inner_size(if g[2] > 700.0 { vec2(g[2], g[3]) } else { vec2(1240.0, 780.0) })
        .with_maximized(max);
    if g[2] > 700.0 && g[0] > -4000.0 {
        v = v.with_position(pos2(g[0], g[1]));
    }
    let options = eframe::NativeOptions { viewport: v, centered: g[2] < 700.0, ..Default::default() };
    // Los datos se leen mientras se crea la ventana.
    let data = std::thread::spawn(store::load_all);
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(App::new(cc, data.join().unwrap(), g)))))
}
