//! Guion de pruebas (solo con `--features prueba`): mueve la app como una
//! persona y guarda capturas. POPMUSIC_GUION = pasos separados por `;`.
use super::App;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, ViewportCommand, pos2, vec2};

#[derive(Default)]
pub struct Script {
    steps: Vec<Vec<String>>,
    i: usize,
    wait: f64,
    queue: Vec<Event>,
    /// Lo mismo para la píldora.
    small: Vec<Event>,
    /// Milisegundos entre fotogramas y de trabajo propio (sin la espera de pantalla).
    frames: Vec<(f32, f32)>,
    last: Option<std::time::Instant>,
    pub waited: f32,
    waited_before: f32,
    shot: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}
impl Script {
    pub fn frame(&mut self, cpu: Option<f32>) {
        let now = std::time::Instant::now();
        if let Some(t) = self.last {
            let work = cpu.unwrap_or(0.0) * 1000.0 - self.waited_before;
            self.frames.push(((now - t).as_secs_f32() * 1000.0, work.max(0.0)));
        }
        self.last = Some(now);
        self.waited_before = std::mem::take(&mut self.waited);
    }
    pub fn load() -> Self {
        let s = std::env::var("POPMUSIC_GUION").unwrap_or_default();
        let steps = s.split(';').map(|p| p.trim().splitn(4, ' ').map(Into::into).collect()).filter(|v: &Vec<String>| !v[0].is_empty()).collect();
        Self { steps, ..Default::default() }
    }
    pub fn feed(&mut self, i: &mut egui::RawInput) {
        // La píldora también pasa por aquí: los pasos son solo para la principal.
        if i.viewport_id != egui::ViewportId::ROOT {
            if !self.small.is_empty() {
                i.events.push(self.small.remove(0));
            }
            return;
        }
        if !self.steps.is_empty() {
            i.focused = true;
            i.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerGone | Event::WindowFocused(_)));
        }
        if !self.queue.is_empty() {
            i.events.push(self.queue.remove(0));
        }
    }
}
impl App {
    pub fn script_tick(&mut self, ctx: &egui::Context) {
        if self.script.i >= self.script.steps.len() && self.script.queue.is_empty() && self.script.shot.is_none() {
            return;
        }
        ctx.request_repaint();
        if self.script.shot.as_ref().is_some_and(|d| d.load(std::sync::atomic::Ordering::Relaxed)) {
            self.script.shot = None;
        }
        if self.script.shot.is_some() || !self.script.queue.is_empty() || self.cx.now < self.script.wait {
            return;
        }
        let Some(s) = self.script.steps.get(self.script.i).cloned() else { return };
        self.script.i += 1;
        let n = |i: usize| s.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let q = &mut self.script.queue;
        let key = |k, m| Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m };
        match s[0].as_str() {
            "espera" => self.script.wait = self.cx.now + n(1) as f64,
            "foto" | "pildora" => {
                let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.script.shot = Some(done.clone());
                let f = s[1].clone();
                let v = if s[0] == "foto" { egui::ViewportId::ROOT } else { super::overlay::id() };
                ctx.request_repaint_of(v);
                ctx.send_viewport_cmd_to(v, ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    let px: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                    let _ = image::save_buffer(f, &px, img.size()[0] as u32, img.size()[1] as u32, image::ColorType::Rgba8);
                    done.store(true, std::sync::atomic::Ordering::Relaxed);
                })));
            }
            "toca" => {
                let pos = pos2(n(1), n(2));
                let b = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
                self.script.small.extend([Event::PointerMoved(pos), Event::PointerMoved(pos), b(true), b(false)]);
                if n(3) > 1.0 {
                    self.script.small.extend([b(true), b(false)]);
                }
                ctx.request_repaint_of(super::overlay::id());
            }
            "mover" => q.push(Event::PointerMoved(pos2(n(1), n(2)))),
            c @ ("clic" | "derecho" | "doble") => {
                let (p, b) = (pos2(n(1), n(2)), if c == "derecho" { PointerButton::Secondary } else { PointerButton::Primary });
                q.push(Event::PointerMoved(p));
                q.push(Event::PointerMoved(p));
                for _ in 0..if c == "doble" { 2 } else { 1 } {
                    for pressed in [true, false] {
                        q.push(Event::PointerButton { pos: p, button: b, pressed, modifiers: Modifiers::NONE });
                    }
                }
            }
            "aprieta" | "suelta" => {
                let pos = pos2(n(1), n(2));
                q.push(Event::PointerMoved(pos));
                q.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: s[0] == "aprieta", modifiers: Modifiers::NONE });
            }
            "arrastra" => {
                let (a, b) = (pos2(n(1), n(2)), pos2(n(3), n(2)));
                q.push(Event::PointerMoved(a));
                q.push(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
                (1..=10).for_each(|i| q.push(Event::PointerMoved(a + (b - a) * (i as f32 / 10.0))));
                q.push(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            }
            "rueda" => (0..n(2).max(1.0) as i32).for_each(|_| q.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, n(1)), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE })),
            "texto" => q.push(Event::Text(s[1..].join(" "))),
            "tecla" => {
                let m = if s.get(2).is_some_and(|x| x == "ctrl") { Modifiers::CTRL | Modifiers::COMMAND } else { Modifiers::NONE };
                q.push(key(Key::from_name(&s[1]).expect("tecla"), m));
            }
            "tam" => ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(n(1), n(2)))),
            "maximiza" => ctx.send_viewport_cmd(ViewportCommand::Maximized(n(1) > 0.0)),
            "minimiza" => {
                self.over.on_minimize(ctx, &self.cx);
                ctx.send_viewport_cmd(ViewportCommand::Minimized(n(1) > 0.0));
            }
            "estado" => {
                let v = &self.cx.snap;
                let t = v.current().map(|t| format!("{} - {}", t.artists, t.title));
                println!("[{:.2}] ruta {:?} | {:?} suena={} carga={} pos={:.1}/{:.1} cola={}/{} | secciones {} | letra {} | mezcla={} repite={:?}", self.cx.now, self.route(), t, v.playing, v.loading, v.pos() / 1000.0, v.dur / 1000.0, v.index + 1, v.tracks.len(), self.feed.sections.len(), self.ly.lines.len(), v.shuffle, v.repeat);
            }
            "ritmo" => {
                let v = std::mem::take(&mut self.script.frames);
                if !v.is_empty() {
                    let n = v.len() as f32;
                    let (mut gap, mut work): (Vec<f32>, Vec<f32>) = v.into_iter().unzip();
                    gap.sort_by(f32::total_cmp);
                    work.sort_by(f32::total_cmp);
                    let at = |v: &[f32], p: f32| v[((v.len() - 1) as f32 * p) as usize];
                    let slow = gap.iter().filter(|g| **g > 20.0).count();
                    println!(
                        "{:<14} {:>4.0} fps | entre fotogramas p50 {:.1} p99 {:.1} peor {:.0} ms, {slow} tirones | trabajo p50 {:.1} p99 {:.1} peor {:.0} ms",
                        s.get(1).map_or("", |x| x), n * 1000.0 / gap.iter().sum::<f32>(), at(&gap, 0.5), at(&gap, 0.99), at(&gap, 1.0), at(&work, 0.5), at(&work, 0.99), at(&work, 1.0)
                    );
                }
            }
            "cierra" => ctx.send_viewport_cmd(ViewportCommand::Close),
            x => eprintln!("paso desconocido: {x}"),
        }
    }
}
