//! Letra tal como la usa la app, en JSON: cargo run --release --example letras -- "título" "artista" ms
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    println!("{}", serde_json::to_string(&popmusic::net::lyrics_for(&a[0], &a[1], a[2].parse().unwrap(), a.get(3).map_or("", |x| x))).unwrap());
}
