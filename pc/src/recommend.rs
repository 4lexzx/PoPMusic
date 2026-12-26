//! Recomendaciones del inicio: misma lógica que la app móvil. Perfil por lo que
//! guardas, éxitos de tus artistas y parecidos a un solo salto; nunca repite.
use crate::{net, text::*, types::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mix {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub cover: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Items {
    Tracks(Vec<Track>),
    Mixes(Vec<Mix>),
    Artists(Vec<Artist>),
    Playlists(Vec<RemotePlaylist>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub items: Items,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seed {
    pub name: String,
    pub weight: f64,
    pub sample: Track,
}

pub const GENRES: &[(u32, &str)] = &[
    (132, "Pop"), (116, "Rap / Hip-Hop"), (197, "Latina"), (152, "Rock"), (113, "Dance"), (85, "Alternativa"), (165, "R&B"), (106, "Electro"),
    (98, "Clásica"), (129, "Jazz"), (84, "Country"), (466, "Folk"), (464, "Metal"), (144, "Reggae"), (153, "Blues"), (173, "Cine y juegos"),
];

/// Géneros de la app del celular → catálogo de la PC (gana el primero que encaje).
const LIKES: &[(&str, u32)] = &[
    ("reggaeton", 197), ("latin", 197), ("salsa", 197), ("bachata", 197), ("cumbia", 197), ("merengue", 197), ("corrido", 197), ("regional", 197), ("banda", 197), ("balada", 197),
    ("trap", 116), ("rap", 116), ("hip", 116), ("r&b", 165), ("soul", 165), ("metal", 464), ("indie", 85), ("altern", 85), ("rock", 152), ("electr", 106), ("house", 106), ("techno", 106),
    ("dance", 113), ("edm", 113), ("k-pop", 132), ("pop", 132), ("jazz", 129), ("blues", 153), ("clasic", 98), ("country", 84), ("folk", 466), ("reggae", 144), ("banda sonora", 173), ("cine", 173),
];

/// Artistas que más tienes guardados, por peso.
pub fn profile(favorites: &[Track], recent: &[Track], playlist_songs: &[Track]) -> Vec<Seed> {
    let mut order: Vec<Seed> = vec![];
    let mut ix: HashMap<String, usize> = HashMap::new();
    let mut add = |t: &Track, w: f64| {
        let name = main_artist(&t.artists);
        if name.is_empty() {
            return;
        }
        match ix.get(&name.to_lowercase()) {
            Some(&i) => order[i].weight += w,
            None => {
                ix.insert(name.to_lowercase(), order.len());
                order.push(Seed { name, weight: w, sample: t.clone() });
            }
        }
    };
    favorites.iter().take(400).for_each(|t| add(t, 3.0));
    playlist_songs.iter().take(1500).for_each(|t| add(t, 2.0));
    recent.iter().take(100).enumerate().for_each(|(i, t)| add(t, 1.2 * (1.0 - i as f64 / 140.0)));
    order.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    order
}

/// Intercala listas: a1, b1, c1, a2, b2…
pub fn interleave(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let max = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![];
    for i in 0..max {
        out.extend(lists.iter().filter_map(|l| l.get(i).cloned()));
    }
    out
}

/// Generador pequeño (xorshift): basta para barajar.
pub struct Rng(u64);
impl Default for Rng {
    fn default() -> Self {
        Self(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1)
    }
}
impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
    pub fn shuffled<T>(&mut self, mut v: Vec<T>) -> Vec<T> {
        self.shuffle(&mut v);
        v
    }
}

#[derive(Clone)]
enum Task {
    Mixes(Vec<Seed>),
    Hits(Seed),
    Because(Seed),
    Artists(Vec<Seed>),
    Genre(usize),
    Country,
    Trending,
    Playlists,
    More(Seed, usize),
    Nearby(Seed),
    Discover(String, String, String),
    GenreTop(u32, &'static str, String),
}

pub struct Engine {
    seen: HashSet<String>,
    shown: HashSet<String>,
    known: HashSet<String>,
    tasks: VecDeque<Task>,
    nearby: VecDeque<(String, String, String)>,
    nearby_seen: HashSet<String>,
    seeds: Vec<Seed>,
    country: String,
    round: usize,
    /// Géneros que elegiste en tus gustos.
    liked: Vec<(u32, &'static str)>,
    genres: Option<Vec<(u32, &'static str)>>,
}

/// Lo que devuelve una petición antes de quitar repetidas.
#[derive(Default)]
struct Raw {
    section: Option<Section>,
    max: usize,
    /// Quita lo que ya tienes guardado (descubrimientos).
    fresh: bool,
    min: usize,
    near: Vec<Artist>,
    via: String,
}

impl Engine {
    pub fn new(fav: &[Track], recent: &[Track], country: &str, pl: &[Track]) -> Self {
        let mut seeds = profile(fav, recent, pl);
        seeds.truncate(24);
        let mut e = Self {
            seen: Default::default(),
            shown: Default::default(),
            known: fav.iter().chain(pl).map(song_key).collect(),
            tasks: Default::default(),
            nearby: Default::default(),
            nearby_seen: Default::default(),
            seeds,
            country: country.into(),
            round: 0,
            liked: vec![],
            genres: None,
        };
        e.plan();
        e
    }

    /// Los géneros de tus gustos van por delante de los detectados.
    pub fn liking(mut self, genres: &[&str]) -> Self {
        for g in genres {
            let g = strip_marks(g).to_lowercase();
            if let Some(x) = LIKES.iter().find(|x| g.contains(x.0)).and_then(|x| GENRES.iter().find(|y| y.0 == x.1))
                && !self.liked.contains(x)
            {
                self.liked.push(*x);
            }
        }
        if self.seeds.is_empty() {
            for (n, g) in self.liked.iter().enumerate().rev() {
                self.tasks.push_front(Task::GenreTop(g.0, g.1, format!("gusto-{n}")));
            }
        }
        self
    }

    fn plan(&mut self) {
        let s = self.seeds.clone();
        let t = &mut self.tasks;
        if s.is_empty() {
            t.extend([Task::Country, Task::Trending, Task::Playlists]);
            return;
        }
        t.push_back(Task::Mixes(s.iter().take(6).cloned().collect()));
        for x in s.iter().take(3) {
            t.push_back(Task::Hits(x.clone()));
            t.push_back(Task::Because(x.clone()));
        }
        t.push_back(Task::Artists(s.iter().take(10).cloned().collect()));
        t.push_back(Task::Genre(0));
        for x in s.iter().skip(3).take(7) {
            t.push_back(Task::Hits(x.clone()));
            t.push_back(Task::Because(x.clone()));
        }
        t.push_back(Task::Country);
        t.push_back(Task::Genre(1));
    }

    /// Las canciones de un feed guardado ya se vieron: no se repiten.
    pub fn mark_seen(&mut self, secs: &[Section]) {
        for s in secs {
            self.shown.insert(s.key.clone());
            if let Items::Tracks(t) = &s.items {
                self.seen.extend(t.iter().map(song_key));
            }
        }
    }

    fn take(&mut self, tracks: Vec<Track>, max: usize, fresh: bool) -> Vec<Track> {
        let mut out = vec![];
        for t in tracks {
            let k = song_key(&t);
            if self.seen.contains(&k) || (fresh && self.known.contains(&k)) {
                continue;
            }
            self.seen.insert(k);
            out.push(t);
            if out.len() >= max {
                break;
            }
        }
        out
    }

    fn refill(&mut self) {
        self.round += 1;
        let r = self.round;
        let n = self.seeds.len();
        if n == 0 {
            let g = GENRES[(r - 1) % GENRES.len()];
            self.tasks.push_back(Task::GenreTop(g.0, g.1, format!("cold-{r}")));
        }
        for _ in 0..if n == 0 { 2 } else { 3 } {
            if let Some((a, b, c)) = self.nearby.pop_front() {
                self.tasks.push_back(Task::Discover(a, b, c));
            }
        }
        if n == 0 {
            return;
        }
        let page = r * 2 / n + 1;
        let (a, b) = ((r * 2 - 2) % n, (r * 2 - 1) % n);
        self.tasks.push_back(Task::More(self.seeds[a].clone(), page));
        if a != b {
            self.tasks.push_back(Task::More(self.seeds[b].clone(), page));
        }
        if self.nearby.len() < 3 {
            self.tasks.push_back(Task::Nearby(self.seeds[(r + 9) % n].clone()));
        }
        if r % 4 == 0 {
            self.tasks.push_back(Task::Genre(r));
        }
    }

    fn add_nearby(&mut self, artists: Vec<Artist>, via: &str) {
        for a in artists {
            if self.nearby_seen.contains(&a.id) || self.seeds.iter().any(|s| s.name.to_lowercase() == a.name.to_lowercase()) {
                continue;
            }
            self.nearby_seen.insert(a.id.clone());
            self.nearby.push_back((a.id, a.name, via.into()));
        }
    }

    /// Siguiente tanda: se pide todo a la vez y se devuelve en orden.
    pub fn next(&mut self, count: usize) -> Vec<Section> {
        let mut out = vec![];
        for _ in 0..12 {
            if out.len() >= count {
                break;
            }
            for _ in 0..8 {
                if self.tasks.len() >= count {
                    break;
                }
                self.refill();
            }
            if self.genres.is_none() && self.tasks.iter().take(count).any(|t| matches!(t, Task::Genre(_))) {
                let mut g = self.liked.clone();
                g.extend(detect_genres(&self.seeds).into_iter().filter(|x| !self.liked.contains(x)));
                self.genres = Some(g);
            }
            let batch: Vec<Task> = (0..count - out.len()).filter_map(|_| self.tasks.pop_front()).collect();
            let genres = self.genres.clone().unwrap_or_default();
            let (shown, country) = (&self.shown, &self.country);
            let raws = net::par(&batch, |t| fetch(t, shown, country, &genres).unwrap_or_default());
            for r in raws {
                self.add_nearby(r.near, &r.via);
                let Some(mut s) = r.section else { continue };
                if let Items::Tracks(t) = s.items {
                    let t = self.take(t, r.max, r.fresh);
                    if t.len() < r.min {
                        continue;
                    }
                    s.items = Items::Tracks(t);
                }
                if self.shown.insert(s.key.clone()) {
                    out.push(s);
                }
            }
        }
        out
    }
}

fn sec(key: String, title: String, subtitle: impl Into<String>, items: Items) -> Option<Section> {
    Some(Section { key, title, subtitle: subtitle.into(), items })
}

fn mix_of(s: &Seed) -> Option<Mix> {
    let id = net::artist_id_for(&s.sample)?;
    let mut seen = HashSet::new();
    let radio = Rng::default().shuffled(net::radio(&id, 50).ok()?);
    let tracks: Vec<Track> = radio.into_iter().filter(|t| seen.insert(song_key(t))).collect();
    if tracks.len() < 8 {
        return None;
    }
    let mut others: Vec<String> = vec![];
    for n in tracks.iter().map(|t| main_artist(&t.artists)) {
        if others.len() < 3 && n.to_lowercase() != s.name.to_lowercase() && !others.contains(&n) {
            others.push(n);
        }
    }
    Some(Mix {
        id: format!("mix-{id}"),
        title: s.name.clone(),
        subtitle: if others.is_empty() { "Canciones parecidas".into() } else { format!("{} y más", others.join(", ")) },
        cover: net::artist_info(&id).ok().and_then(|a| a.picture).unwrap_or(s.sample.cover_url.clone()),
        tracks,
    })
}

fn fetch(t: &Task, shown: &HashSet<String>, country: &str, genres: &[(u32, &'static str)]) -> Option<Raw> {
    let mut rng = Rng::default();
    let raw = Raw::default();
    Some(match t {
        Task::Mixes(seeds) => {
            if shown.contains("mixes") {
                return None;
            }
            let mixes: Vec<Mix> = net::par(seeds, mix_of).into_iter().flatten().collect();
            if mixes.is_empty() {
                return None;
            }
            Raw { section: sec("mixes".into(), "Tus mezclas".into(), "Hechas con lo que más escuchas", Items::Mixes(mixes)), ..raw }
        }
        Task::Hits(s) => {
            let id = net::artist_id_for(&s.sample)?;
            if shown.contains(&format!("hits-{id}")) {
                return None;
            }
            let v = net::top(&id, 25, 0).ok()?;
            Raw { section: sec(format!("hits-{id}"), format!("Éxitos de {}", s.name), "De tus artistas", Items::Tracks(v)), max: 14, min: 4, ..raw }
        }
        Task::More(s, page) => {
            let id = net::artist_id_for(&s.sample)?;
            let v = net::top(&id, 25, page * 25).ok()?;
            Raw { section: sec(format!("more-{id}-{page}"), format!("Más de {}", s.name), "Para seguir escuchando", Items::Tracks(v)), max: 14, min: 4, ..raw }
        }
        Task::Because(s) => {
            let id = net::artist_id_for(&s.sample)?;
            if shown.contains(&format!("byl-{id}")) {
                return None;
            }
            let rel = net::related(&id, 12).ok()?;
            let tops = net::par(&rel[..rel.len().min(4)], |a| Rng::default().shuffled(net::top(&a.id, 6, 0).unwrap_or_default()));
            Raw {
                section: sec(format!("byl-{id}"), s.name.clone(), "Porque escuchas", Items::Tracks(interleave(tops))),
                max: 16,
                fresh: true,
                min: 5,
                near: rel.into_iter().skip(4).collect(),
                via: s.name.clone(),
            }
        }
        Task::Nearby(s) => Raw { near: net::related(&net::artist_id_for(&s.sample)?, 10).ok()?, via: s.name.clone(), ..raw },
        Task::Artists(seeds) => {
            if shown.contains("aymml") {
                return None;
            }
            let lists = net::par(seeds, |s| net::artist_id_for(&s.sample).and_then(|id| net::related(&id, 15).ok()).unwrap_or_default());
            let mut score: Vec<(Artist, f64)> = vec![];
            for l in lists {
                for (i, a) in l.into_iter().enumerate() {
                    let w = 1.0 - i as f64 / 20.0;
                    match score.iter_mut().find(|x| x.0.id == a.id) {
                        Some(x) => x.1 += w,
                        None => score.push((a, w)),
                    }
                }
            }
            score.retain(|x| !seeds.iter().any(|s| s.name.to_lowercase() == x.0.name.to_lowercase()));
            score.sort_by(|a, b| b.1.total_cmp(&a.1));
            let v: Vec<Artist> = score.into_iter().take(16).map(|x| x.0).collect();
            if v.len() < 4 {
                return None;
            }
            Raw { section: sec("aymml".into(), "Artistas que te pueden gustar".into(), "Parecidos a los que escuchas", Items::Artists(v)), ..raw }
        }
        Task::Genre(turn) => {
            let g = genres.get(turn % genres.len().max(1))?;
            let v = rng.shuffled(net::chart(g.0).ok()?.tracks);
            Raw { section: sec(format!("yg-{}-{turn}", g.0), format!("Lo mejor de {}", g.1), "Tu género", Items::Tracks(v)), max: 18, fresh: true, min: 5, ..raw }
        }
        Task::GenreTop(id, name, key) => {
            let c = net::chart(*id).ok()?;
            let v = rng.shuffled(c.tracks);
            Raw {
                section: sec(key.clone(), format!("Lo mejor de {name}"), "Género", Items::Tracks(v)),
                max: 18,
                fresh: true,
                min: 5,
                near: c.artists.into_iter().take(6).collect(),
                via: name.to_string(),
            }
        }
        Task::Country => {
            if shown.contains("country") {
                return None;
            }
            let v = net::country_top(country).ok()?;
            Raw { section: sec("country".into(), "Lo más escuchado".into(), "Top de tu país", Items::Tracks(v)), max: 50, min: 1, ..raw }
        }
        Task::Trending => {
            let c = net::chart(0).ok()?;
            Raw {
                section: sec("trending".into(), "Tendencias".into(), "Ahora mismo", Items::Tracks(c.tracks)),
                max: 30,
                min: 5,
                near: c.artists,
                via: "tendencias".into(),
                ..raw
            }
        }
        Task::Playlists => {
            let p = net::chart(0).ok()?.playlists;
            if p.is_empty() {
                return None;
            }
            Raw { section: sec("pl".into(), "Listas destacadas".into(), "Para empezar", Items::Playlists(p)), ..raw }
        }
        Task::Discover(id, name, via) => {
            let v = net::top(id, 15, 0).ok()?;
            Raw { section: sec(format!("disc-{id}"), name.clone(), format!("Parecido a {via}"), Items::Tracks(v)), max: 12, fresh: true, min: 4, ..raw }
        }
    })
}

/// Tus géneros: los de los álbumes de tus artistas principales.
fn detect_genres(seeds: &[Seed]) -> Vec<(u32, &'static str)> {
    let found = net::par(&seeds[..seeds.len().min(6)], |s| {
        let own = s.sample.album.as_ref().map(|a| a.id.clone()).filter(|i| net::is_dz(Some(i)));
        let id = own.or_else(|| Some(net::top(&net::artist_id_for(&s.sample)?, 1, 0).ok()?.first()?.album.as_ref()?.id.clone()))?;
        let g = net::album(&id).ok()?.genre?.to_lowercase();
        let exact = GENRES.iter().find(|x| x.1.to_lowercase() == g);
        exact.or_else(|| GENRES.iter().find(|x| g.contains(x.1.to_lowercase().split(' ').next().unwrap()))).copied()
    });
    let mut count: Vec<((u32, &'static str), usize)> = vec![];
    for (i, g) in found.into_iter().enumerate() {
        let Some(g) = g else { continue };
        match count.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1 += 6 - i,
            None => count.push((g, 6 - i)),
        }
    }
    count.sort_by_key(|x| std::cmp::Reverse(x.1));
    count.into_iter().take(3).map(|x| x.0).collect()
}

/// Canciones parecidas para seguir sonando al acabar la cola (máx. 3 por artista).
pub fn similar_to(track: &Track, exclude: &[Track], count: usize) -> Vec<Track> {
    let Some(id) = net::artist_id_for(track) else { return vec![] };
    let rel = net::related(&id, 4).unwrap_or_default();
    let mut lists = vec![Rng::default().shuffled(net::radio(&id, 60).unwrap_or_default())];
    lists.extend(net::par(&rel[..rel.len().min(3)], |a| net::top(&a.id, 5, 0).unwrap_or_default()));
    pick_similar(track, exclude, interleave(lists), count)
}

pub fn pick_similar(track: &Track, exclude: &[Track], pool: Vec<Track>, count: usize) -> Vec<Track> {
    let mut skip: HashSet<String> = exclude.iter().map(song_key).collect();
    skip.insert(song_key(track));
    let mut per: HashMap<String, usize> = HashMap::new();
    let mut out = vec![];
    for t in pool {
        let n = per.entry(main_artist(&t.artists).to_lowercase()).or_default();
        if *n >= 3 || !skip.insert(song_key(&t)) {
            continue;
        }
        *n += 1;
        out.push(t);
        if out.len() >= count {
            break;
        }
    }
    out
}
