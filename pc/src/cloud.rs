//! Biblioteca en la nube: la misma para la PC y el celular (este archivo lo
//! compilan las dos apps). Cada me gusta, lista, álbum o artista es una fila de
//! `library_items` (ver `supabase/biblioteca.sql`).
//!
//! Se compara lo de este equipo con lo que había en la última sincronización:
//! así se sabe qué cambió aquí y qué cambió fuera, y se junta sin perder nada.
use crate::{
    net::{AGENT, Res},
    text::{cloud_key, enc},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const FAVORITE: &str = "favorite";
pub const PLAYLIST: &str = "playlist";
/// Géneros y artistas elegidos: una sola fila.
pub const TASTE: &str = "taste";
const PAGE: usize = 500;

#[derive(Clone)]
pub struct Server {
    pub url: String,
    pub key: String,
    pub token: String,
    pub user: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub kind: String,
    pub id: String,
    pub data: Value,
}
/// Lo que hay que cambiar en este equipo. Sin `data`: quitarlo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub kind: String,
    pub id: String,
    pub data: Option<Value>,
}
/// Lo que se vio en la última sincronización.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub user: String,
    since: String,
    base: BTreeMap<String, Value>,
}
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Outcome {
    pub changes: Vec<Change>,
    /// Es otra cuenta: lo de la anterior se aparta antes de aplicar los cambios.
    pub switched: bool,
    pub pushed: usize,
    /// Se guarda solo si la biblioteca no cambió mientras tanto.
    pub state: State,
}

/// Canción en el formato común. `key`: la que ya tuviera, si vino de la nube.
pub fn song(key: Option<&str>, title: &str, artist: &str, ms: f64, cover: &str) -> Map<String, Value> {
    let key = key.filter(|k| !k.is_empty()).map(str::to_string).unwrap_or_else(|| cloud_key(title, artist));
    let Value::Object(m) = json!({ "key": key, "title": title, "artist": artist, "ms": ms.round(), "cover": cover }) else { unreachable!() };
    m
}
fn song_key(v: &Value) -> String {
    match v["key"].as_str() {
        Some(k) if !k.is_empty() => k.into(),
        _ => cloud_key(v["title"].as_str().unwrap_or(""), v["artist"].as_str().unwrap_or("")),
    }
}
fn songs(v: &Value) -> Vec<(String, Value)> {
    let mut seen = HashSet::new();
    v["songs"].as_array().into_iter().flatten().map(|s| (song_key(s), s.clone())).filter(|s| seen.insert(s.0.clone())).collect()
}
/// Lo que cuenta como cambio: en las listas, el nombre y las canciones; en lo
/// demás, solo que esté.
fn sign(kind: &str, v: &Value) -> Value {
    if kind == TASTE {
        return v.clone();
    }
    if kind != PLAYLIST {
        return json!(1);
    }
    json!([v["name"], songs(v).into_iter().map(|s| s.0).collect::<Vec<_>>(), v["extra"]])
}
fn keys_of(sig: &Value) -> Vec<&str> {
    sig[1].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// Una lista cambiada en los dos sitios: se suman las canciones añadidas y se
/// quitan las quitadas en cualquiera de ellos.
fn merge(base: &Value, here: &Value, there: &Value) -> Value {
    let old: HashSet<&str> = keys_of(base).into_iter().collect();
    let (l, r) = (songs(here), songs(there));
    let (lk, rk): (HashSet<&str>, HashSet<&str>) = (l.iter().map(|s| s.0.as_str()).collect(), r.iter().map(|s| s.0.as_str()).collect());
    let pick = |mine: &'static str| if here[mine] != base[if mine == "name" { 0 } else { 2 }] && !here[mine].is_null() { here[mine].clone() } else { there[mine].clone() };
    let mut out: Vec<Value> = l.iter().filter(|s| rk.contains(s.0.as_str()) || !old.contains(s.0.as_str())).map(|s| s.1.clone()).collect();
    out.extend(r.iter().filter(|s| !lk.contains(s.0.as_str()) && !old.contains(s.0.as_str())).map(|s| s.1.clone()));
    let mut v = there.clone();
    (v["name"], v["extra"], v["songs"]) = (pick("name"), pick("extra"), out.into());
    v
}

fn fail(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401 | 403) => "sesion".into(),
        ureq::Error::StatusCode(404) => "Falta crear la tabla de la biblioteca en Supabase".into(),
        ureq::Error::StatusCode(c) => format!("La nube respondió {c}"),
        _ => "Sin conexión con la nube".into(),
    }
}
impl Server {
    fn pull(&self, since: &str) -> Res<Vec<Value>> {
        let mut all = vec![];
        loop {
            let mut u = format!(
                "{}/rest/v1/library_items?select=kind,item_id,data,deleted,updated_at&user_id=eq.{}&order=updated_at,kind,item_id&limit={PAGE}&offset={}",
                self.url,
                enc(&self.user),
                all.len()
            );
            if !since.is_empty() {
                u += &format!("&updated_at=gte.{}", enc(since));
            }
            let mut r = AGENT.get(&u).header("apikey", &self.key).header("Authorization", format!("Bearer {}", self.token)).call().map_err(fail)?;
            let v: Vec<Value> = r.body_mut().with_config().limit(64 << 20).read_json().map_err(|e| e.to_string())?;
            let n = v.len();
            all.extend(v);
            if n < PAGE {
                return Ok(all);
            }
        }
    }
    fn push(&self, rows: &[Value]) -> Res<()> {
        for c in rows.chunks(100) {
            AGENT
                .post(format!("{}/rest/v1/library_items?on_conflict=user_id,kind,item_id", self.url))
                .header("apikey", &self.key)
                .header("Authorization", format!("Bearer {}", self.token))
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .send_json(c)
                .map_err(fail)?;
        }
        Ok(())
    }
}

/// `kinds`: lo que este equipo sabe guardar; lo demás ni se toca.
/// `cleared`: se borró la biblioteca a propósito.
pub fn sync(s: &Server, device: &str, kinds: &[&str], old: &State, local: Vec<Item>, full: bool, cleared: bool) -> Res<Outcome> {
    if s.user.is_empty() {
        return Err("sesion".into());
    }
    let switched = !old.user.is_empty() && old.user != s.user;
    let mut here: HashMap<String, Item> = if switched { vec![] } else { local }.into_iter().map(|i| (format!("{}|{}", i.kind, i.id), i)).collect();
    // Una biblioteca que aparece vacía de golpe es un archivo perdido, no una
    // orden de borrarlo todo: se recupera de la nube.
    let lost = here.is_empty() && old.base.len() >= 3 && !cleared;
    let mut st = if switched || lost || old.user.is_empty() { State { user: s.user.clone(), ..Default::default() } } else { old.clone() };
    let rows = s.pull(if full { "" } else { &st.since })?;

    let mut there: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for r in &rows {
        let (Some(k), Some(id)) = (r["kind"].as_str(), r["item_id"].as_str()) else { continue };
        if let Some(t) = r["updated_at"].as_str() {
            st.since = t.into();
        }
        if kinds.contains(&k) {
            there.insert(format!("{k}|{id}"), (r["deleted"] != true).then(|| r["data"].clone()));
        }
    }
    let mut keys: Vec<String> = here.keys().chain(st.base.keys()).chain(there.keys()).cloned().collect();
    keys.sort();
    keys.dedup();

    let mut out = Outcome { switched, ..Default::default() };
    let mut up = vec![];
    for k in keys {
        let (kind, id) = k.split_once('|').unwrap();
        let base = st.base.get(&k).cloned();
        let mine = here.remove(&k).map(|i| i.data);
        let my = mine.as_ref().map(|d| sign(kind, d));
        let (far, news) = match there.get(&k) {
            Some(v) => (v.clone(), v.as_ref().map(|d| sign(kind, d)) != base),
            None => (None, false),
        };
        let far_sig = far.as_ref().map(|d| sign(kind, d));
        let edited = my != base;
        let end = match (edited, news) {
            (false, false) => continue,
            // Cambió fuera.
            (false, true) => far,
            // Cambió aquí.
            (true, false) => mine,
            (true, true) => match (mine, far) {
                (Some(a), Some(b)) if kind == PLAYLIST && my != far_sig => Some(merge(base.as_ref().unwrap_or(&Value::Null), &a, &b)),
                (Some(_), Some(b)) => Some(b),
                // Borrada en un lado y cambiada en el otro: se conserva.
                (a, b) => a.or(b),
            },
        };
        let sig = end.as_ref().map(|d| sign(kind, d));
        if sig != my {
            out.changes.push(Change { kind: kind.into(), id: id.into(), data: end.clone() });
        }
        // Sin noticias, en la nube está lo de la última vez.
        if sig != if news { far_sig } else { base } {
            let data = end.unwrap_or_else(|| json!({}));
            up.push(json!({ "user_id": s.user, "kind": kind, "item_id": id, "data": data, "device": device, "deleted": sig.is_none() }));
        }
        match sig {
            Some(v) => st.base.insert(k, v),
            None => st.base.remove(&k),
        };
    }
    s.push(&up)?;
    out.pushed = up.len();
    out.state = st;
    Ok(out)
}

/// Entrada del celular: todo en un JSON.
#[allow(dead_code)] // La PC llama a `sync` directamente.
pub fn sync_json(ask: &str) -> String {
    let run = || -> Res<Outcome> {
        let v: Value = serde_json::from_str(ask).map_err(|e| e.to_string())?;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let sv = Server { url: s("url").trim_end_matches('/').into(), key: s("key"), token: s("token"), user: s("user") };
        let old = serde_json::from_value(v["state"].clone()).unwrap_or_default();
        let items = serde_json::from_value(v["items"].clone()).map_err(|e| e.to_string())?;
        sync(&sv, "celular", &[FAVORITE, PLAYLIST, TASTE], &old, items, v["full"] == true, false)
    };
    match run() {
        Ok(o) => serde_json::to_string(&o).unwrap_or_default(),
        Err(e) => json!({ "error": e }).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    #[test]
    fn misma_cancion_misma_clave() {
        let k = cloud_key("Good Feeling", "Flo Rida");
        for (t, a) in [
            ("Flo Rida - Good Feeling [Official Video]", "Flo Rida"),
            ("Flo Rida - Good Feeling (Official Video)", "FloRidaVEVO"),
            ("Good Feeling", "Flo Rida - Topic"),
            ("Good Feeling (Official Audio)", "Flo Rida, Etta James"),
            ("Flo Rida - Good Feeling (Lyrics)", "Letras y más"),
        ] {
            assert_eq!(cloud_key(t, a), k, "{t} · {a}");
        }
        assert_eq!(cloud_key("Corazón (feat. X)", "Maluma"), cloud_key("Corazon", "Maluma & Nego do Borel"));
        assert_ne!(cloud_key("Good Feeling (Remix)", "Flo Rida"), k);
        assert_ne!(cloud_key("夜に駆ける", "YOASOBI"), cloud_key("群青", "YOASOBI"));
    }

    type Db = Arc<Mutex<Vec<Value>>>;
    /// Supabase de mentira: guarda filas y pone la hora.
    fn server() -> (Server, Db) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let db: Db = Default::default();
        let d = db.clone();
        std::thread::spawn(move || {
            let mut clock = 0;
            for mut c in l.incoming().flatten() {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let (mut first, mut len, mut line) = (String::new(), 0, String::new());
                r.read_line(&mut first).unwrap();
                while r.read_line(&mut line).is_ok_and(|n| n > 2) {
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let mut db = d.lock().unwrap();
                let out = if first.starts_with("POST") {
                    for mut n in serde_json::from_slice::<Vec<Value>>(&body).unwrap() {
                        clock += 1;
                        n["updated_at"] = json!(format!("{clock:06}"));
                        db.retain(|o| ["user_id", "kind", "item_id"].iter().any(|k| o[k] != n[k]));
                        db.push(n);
                    }
                    String::new()
                } else {
                    let arg = |k: &str| first.split([' ', '?', '&']).find_map(|p| p.strip_prefix(k)).unwrap_or("").to_string();
                    let (user, since) = (arg("user_id=eq."), arg("updated_at=gte."));
                    let (n, at): (usize, usize) = (arg("limit=").parse().unwrap(), arg("offset=").parse().unwrap());
                    let v: Vec<_> = db.iter().filter(|r| r["user_id"] == *user && r["updated_at"].as_str().unwrap() >= since.as_str()).skip(at).take(n).collect();
                    serde_json::to_string(&v).unwrap()
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).as_bytes());
            }
        });
        (Server { url, key: "k".into(), token: "t".into(), user: "ana".into() }, db)
    }

    /// Un equipo con su biblioteca.
    struct Dev(&'static str, Vec<Item>, State);
    impl Dev {
        fn new(n: &'static str) -> Self {
            Self(n, vec![], State::default())
        }
        fn kinds(&self) -> &'static [&'static str] {
            if self.0 == "pc" { &["favorite", "playlist", "album"] } else { &["favorite", "playlist"] }
        }
        fn put(&mut self, kind: &str, id: &str, data: Value) {
            self.1.retain(|i| i.kind != kind || i.id != id);
            self.1.push(Item { kind: kind.into(), id: id.into(), data });
        }
        fn del(&mut self, kind: &str, id: &str) {
            self.1.retain(|i| i.kind != kind || i.id != id);
        }
        fn fav(&mut self, t: &str) {
            let s = Value::Object(song(None, t, "Ana", 1000.0, ""));
            self.put(FAVORITE, &song_key(&s), s);
        }
        fn list(&mut self, id: &str, name: &str, s: &[&str]) {
            let v: Vec<_> = s.iter().map(|t| Value::Object(song(None, t, "Ana", 1000.0, ""))).collect();
            self.put(PLAYLIST, id, json!({ "name": name, "songs": v }));
        }
        fn sync(&mut self, s: &Server) -> Outcome {
            let o = sync(s, self.0, self.kinds(), &self.2, self.1.clone(), false, false).unwrap();
            if o.switched {
                self.1.clear();
            }
            for c in o.changes.clone() {
                match c.data {
                    Some(d) => self.put(&c.kind, &c.id, d),
                    None => self.del(&c.kind, &c.id),
                }
            }
            self.2 = o.state.clone();
            o
        }
        fn titles(&self, id: &str) -> Vec<String> {
            let l = self.1.iter().find(|i| i.id == id).unwrap();
            l.data["songs"].as_array().unwrap().iter().map(|s| s["title"].as_str().unwrap().into()).collect()
        }
        fn favs(&self) -> Vec<String> {
            let mut v: Vec<String> = self.1.iter().filter(|i| i.kind == FAVORITE).map(|i| i.data["title"].as_str().unwrap().into()).collect();
            v.sort();
            v
        }
    }

    #[test]
    fn pc_y_celular_quedan_iguales() {
        let (s, db) = server();
        let (mut pc, mut cel) = (Dev::new("pc"), Dev::new("celular"));
        // La primera vez se juntan sin perder ni repetir nada.
        ["uno", "dos"].iter().for_each(|t| pc.fav(t));
        ["dos", "tres"].iter().for_each(|t| cel.fav(t));
        pc.list("L", "Viaje", &["a", "b", "c"]);
        pc.put("album", "dz:1", json!({ "title": "X" }));
        pc.sync(&s);
        cel.sync(&s);
        pc.sync(&s);
        assert_eq!(pc.favs(), ["dos", "tres", "uno"]);
        assert_eq!(pc.favs(), cel.favs());
        assert_eq!(cel.titles("L"), ["a", "b", "c"]);
        // Sin cambios no se sube ni se toca nada.
        for d in [&mut pc, &mut cel] {
            let o = d.sync(&s);
            assert_eq!((o.pushed, o.changes.len()), (0, 0));
        }
        // El celular no sabe de álbumes: no los borra.
        assert!(db.lock().unwrap().iter().any(|r| r["kind"] == "album" && r["deleted"] == false && r["device"] == "pc"));
        // Los dos cambian la misma lista a la vez.
        pc.list("L", "Viaje", &["a", "c", "nueva pc"]);
        cel.list("L", "Viaje 2", &["a", "b", "c", "nueva cel"]);
        cel.sync(&s);
        pc.sync(&s);
        cel.sync(&s);
        let mut t = pc.titles("L");
        t.sort();
        assert_eq!(t, ["a", "c", "nueva cel", "nueva pc"]);
        let mut t2 = cel.titles("L");
        t2.sort();
        assert_eq!(t, t2);
        assert_eq!(cel.1.iter().find(|i| i.id == "L").unwrap().data["name"], "Viaje 2");
        assert_eq!(pc.1.iter().find(|i| i.id == "L").unwrap().data["name"], "Viaje 2");
        // Quitar en uno quita en el otro, y volver a añadir vuelve.
        let k = cloud_key("uno", "Ana");
        cel.del(FAVORITE, &k);
        cel.del(PLAYLIST, "L");
        cel.sync(&s);
        pc.sync(&s);
        assert_eq!(pc.favs(), ["dos", "tres"]);
        assert!(!pc.1.iter().any(|i| i.id == "L"));
        pc.fav("uno");
        pc.sync(&s);
        cel.sync(&s);
        assert_eq!(cel.favs(), ["dos", "tres", "uno"]);
    }

    #[test]
    fn no_se_pierde_ni_se_mezcla() {
        let (s, db) = server();
        let mut pc = Dev::new("pc");
        ["uno", "dos", "tres", "cuatro"].iter().for_each(|t| pc.fav(t));
        pc.sync(&s);
        // El archivo local se estropeó: vuelve todo de la nube.
        pc.1.clear();
        pc.sync(&s);
        assert_eq!(pc.favs().len(), 4);
        assert!(db.lock().unwrap().iter().all(|r| r["deleted"] == false));
        // Otra cuenta en el mismo equipo no recibe la música de la primera.
        let eva = Server { user: "eva".into(), ..s.clone() };
        assert!(pc.sync(&eva).switched);
        assert!(pc.1.is_empty());
        assert!(db.lock().unwrap().iter().all(|r| r["user_id"] == "ana"));
        // Borrarlo todo a propósito sí se respeta.
        pc.sync(&s);
        assert_eq!(pc.favs().len(), 4);
        let o = sync(&s, "pc", pc.kinds(), &pc.2, vec![], false, true).unwrap();
        assert_eq!(o.pushed, 4);
        // Más de una página.
        let mut cel = Dev::new("celular");
        (0..1203).for_each(|i| cel.fav(&format!("t{i}")));
        cel.sync(&s);
        let mut otro = Dev::new("celular");
        otro.sync(&s);
        assert_eq!(otro.favs().len(), 1203);
    }
}
