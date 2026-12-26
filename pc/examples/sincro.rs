//! Compara fuentes de letra para una lista: `sincro lista.tsv carpeta`
//! (cada línea: vídeo, ms, artista, título; separados por tabulador).
use popmusic::net;
/// Oye un archivo del disco pasándolo por ffmpeg (solo para medir).
fn ear_of_file(path: &str) -> Option<popmusic::onset::Ear> {
    let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-i", path, "-ac", "2", "-ar", "44100", "-f", "f32le", "-"]).output().ok()?;
    let mut e = popmusic::onset::Ear::new(44100, 2);
    e.push(o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    Some(e)
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for l in std::fs::read_to_string(&a[0]).unwrap().lines() {
        let c: Vec<&str> = l.split('\t').collect();
        let d: f64 = c[1].parse().unwrap();
        let v = serde_json::json!({
            "youtube": net::timed(c[0]),
            "otras": net::lyrics(c[3], c[2], d),
            "final": net::lyrics_for(c[3], c[2], d, c[0]),
        });
        std::fs::write(format!("{}/{}.letra.json", a[1], c[0]), v.to_string()).unwrap();
        // Con el audio al lado, cuánto hay que correr cada una.
        let ear = ear_of_file(&format!("{}/{}.mp4", a[1], c[0]));
        for k in ["youtube", "otras", "final"] {
            let l: Vec<popmusic::types::LyricLine> = serde_json::from_value(v[k].clone()).unwrap_or_default();
            println!("  {k:8} {:?}", ear.as_ref().and_then(|e| e.offset(&l)));
        }
        println!("{} {}", c[0], c[3]);
    }
}
