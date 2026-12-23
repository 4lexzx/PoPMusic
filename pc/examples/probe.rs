//! Comprobaciones con la red y el audio reales: cargo run --release --example probe -- <qué>
use popmusic::{audio, importer, net, recommend, store};
use std::time::{Duration, Instant};
fn main() {
    let what = std::env::args().nth(1).unwrap_or("todo".into());
    let all = what == "todo";
    if all || what == "datos" {
        let l = store::load_all();
        println!("datos: {} me gusta, {} recientes, {} listas, {} albumes, {} artistas | cola {} | volumen {} tema {:?} pais {}", l.library.favorites.len(), l.library.recent.len(), l.library.playlists.len(), l.library.albums.len(), l.library.artists.len(), l.queue.tracks.len(), l.settings.volume, l.settings.theme, l.settings.country);
    }
    if all || what == "inicio" {
        let l = store::load_all();
        let songs: Vec<_> = l.library.playlists.iter().flat_map(|p| p.tracks.clone()).collect();
        let mut e = recommend::Engine::new(&l.library.favorites, &l.library.recent, &l.settings.country, &songs);
        for n in 1..=4 { let t = Instant::now(); let v = e.next(3); println!("tanda {n} {} ms: {}", t.elapsed().as_millis(), v.iter().map(|s| format!("{} [{}]", s.title, s.subtitle)).collect::<Vec<_>>().join(" · ")); }
    }
    if all || what == "letra" {
        let t = Instant::now();
        let l = net::lyrics("Call Out My Name", "The Weeknd", 228000.0);
        println!("letra {} ms: {} lineas, estimada={:?}, 4a: {:?}", t.elapsed().as_millis(), l.len(), l[0].estimated, l[3].words.as_ref().unwrap().iter().take(3).map(|w| (w.text.clone(), w.t, w.d)).collect::<Vec<_>>());
    }
    if all || what == "importar" {
        let t = Instant::now();
        let r = importer::import("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", |_, _| {}).unwrap();
        println!("importar {} ms: {} · {} canciones, {} sin carátula HD", t.elapsed().as_millis(), r.name, r.tracks.len(), r.missing);
    }
    if all || what == "audio" {
        let r = net::search_all("the weeknd call out my name").unwrap();
        println!("busqueda: {} canciones {} albumes {} artistas", r.tracks.len(), r.albums.len(), r.artists.len());
        let mut out = audio::Output::open("").unwrap();
        for (i, tr) in [&r.tracks[0], &r.tracks[0], &r.tracks[2]].into_iter().enumerate() {
            let t = Instant::now();
            let rd = audio::prepare(tr, None).unwrap();
            let (p, dur) = (t.elapsed().as_millis(), rd.dur);
            out.volume(0.05); out.start(rd, true);
            while out.pos_ms() < 5.0 && t.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(2)); }
            println!("audio {i}: listo {p} ms, suena a los {} ms, dura {:.1} s", t.elapsed().as_millis(), dur / 1000.0);
            std::thread::sleep(Duration::from_millis(1500));
            for s in [150_000.0, 20_000.0] { let t = Instant::now(); out.seek(s); while out.tick() { std::thread::sleep(Duration::from_millis(5)); } let e = t.elapsed().as_millis(); std::thread::sleep(Duration::from_millis(700)); println!("  saltar a {s}: {e} ms, pos {:.0}", out.pos_ms()); }
        }
        println!("salidas: {:?}", audio::devices());
    }
}
