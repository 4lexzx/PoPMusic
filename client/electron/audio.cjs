/**
 * Audio completo con yt-dlp.
 *
 * Cada resolución cuesta ~5-6 s (1,8 s solo en arrancar el ejecutable), así que
 * lo importante es tenerla hecha ANTES del clic:
 *  - cola con prioridad: "play" (el usuario quiere oírla ya) adelanta a las
 *    precargas ("hover" = ratón encima, "next" = siguiente de la cola,
 *    "idle" = listas abiertas, probable primer reproducción);
 *  - como mucho 4 yt-dlp a la vez; si un clic "play" no encuentra hueco, se
 *    mata la precarga menos importante para cedérselo (el clic nunca espera);
 *  - se guarda también el id del vídeo: repetir una canción va directo a
 *    `watch?v=…` y se ahorra la búsqueda de YouTube (~1,3 s);
 *  - caché en disco que sobrevive a reinicios (la URL caduca, el id no).
 */
const path = require('node:path')
const fs = require('node:fs')
const { execFile } = require('node:child_process')

// El ratón encima es la señal más clara de que vas a hacer clic: va antes que la cola.
const PRIORITY = { play: 0, hover: 1, next: 2, idle: 3 }
// Medido en este PC: 4 yt-dlp a la vez resuelven 4 canciones en ~8 s (una sola
// tarda ~5,4 s), así que paralelizar acelera mucho la cola sin frenar nada.
const MAX_PARALLEL = 4
// Las precargas nunca ocupan todos los huecos: siempre queda sitio para un clic.
const MAX_PREFETCH = 3
// Trabajos en espera por prioridad (los viejos se descartan para no acumular).
const QUEUE_CAP = 12

/** Registro en audio-debug.log (lo inyecta main.cjs). */
let log = (msg) => console.log('[PoP Music]', msg)
function setLog(fn) { if (typeof fn === 'function') log = fn }

let binaryPath = null
let cacheFile = null
try {
  const { app } = require('electron')
  if (app && app.isPackaged) {
    const candidate = path.join(process.resourcesPath, 'app.asar.unpacked', 'node_modules', 'ytdlp-nodejs', 'bin', 'yt-dlp.exe')
    if (fs.existsSync(candidate)) binaryPath = candidate
  }
  if (app) cacheFile = path.join(app.getPath('userData'), 'audio-urls.json')
} catch {}

function ytdlpBinary() {
  if (binaryPath) return binaryPath
  const exe = process.platform === 'win32' ? 'yt-dlp.exe' : 'yt-dlp'
  const candidates = [path.join(__dirname, '..', 'node_modules', 'ytdlp-nodejs', 'bin', exe)]
  try {
    candidates.push(path.join(path.dirname(require.resolve('ytdlp-nodejs')), '..', 'bin', exe))
  } catch {}
  return candidates.find((c) => fs.existsSync(c)) || null
}

// ---------- caché (memoria + disco) ----------
/** @type {Map<string, {url?: string, until: number, id?: string}>} */
const cache = new Map()

/** Las URLs de googlevideo traen `expire=<segundos>`: se usan hasta 20 min antes. */
function expiryOf(url) {
  const m = /[?&]expire=(\d+)/.exec(url)
  const at = m ? Number(m[1]) * 1000 : Date.now() + 5 * 3600 * 1000
  return at - 20 * 60 * 1000
}

function loadDisk() {
  if (!cacheFile) return
  try {
    const data = JSON.parse(fs.readFileSync(cacheFile, 'utf8'))
    const now = Date.now()
    for (const [k, v] of Object.entries(data)) {
      if (!v) continue
      if (v.url && v.until > now) cache.set(k, v)
      // El id del vídeo no caduca: se conserva aunque la URL sí.
      else if (v.id) cache.set(k, { id: v.id, until: 0 })
    }
  } catch {}
}
let saveTimer = null
function saveDisk() {
  if (!cacheFile || saveTimer) return
  saveTimer = setTimeout(() => {
    saveTimer = null
    const now = Date.now()
    const out = {}
    for (const [k, v] of cache) if ((v.url && v.until > now) || v.id) out[k] = v
    fs.promises.writeFile(cacheFile, JSON.stringify(out)).catch(() => {})
  }, 1500)
}
loadDisk()

function cached(key) {
  const hit = cache.get(key)
  if (!hit || !hit.url) return null
  if (Date.now() > hit.until) { hit.url = ''; hit.until = 0; return null }
  return hit.url
}

function rememberId(key, id) {
  if (!id) return
  const hit = cache.get(key) || { until: 0 }
  hit.id = id
  cache.set(key, hit)
  saveDisk()
}

// ---------- cola con prioridad ----------
/** @type {{key: string, artist: string, title: string, prio: number, videoId?: string, waiters: Function[]}[]} */
const queue = []
/** @type {Map<string, {prio: number, started: number, killed?: boolean, kill: Function}>} */
const running = new Map()
let active = 0
let activePrefetch = 0
/** Número del último clic de reproducción: todo lo anterior ya no interesa. */
let playSeq = 0

/**
 * Lanza yt-dlp. Con `videoId` va directo al vídeo (sin búsqueda de YouTube).
 * Devuelve la promesa y un `kill` para liberar hueco cuando llega un clic.
 */
function runYtdlp(artist, title, videoId) {
  const bin = ytdlpBinary()
  if (!bin) return { promise: Promise.reject(new Error('yt-dlp no encontrado')), kill: () => {} }
  const target = videoId
    ? `https://www.youtube.com/watch?v=${videoId}`
    : `ytsearch1:${artist} ${title} official audio`
  const args = ['-f', 'bestaudio[protocol=https]/bestaudio', '--no-warnings', '--no-playlist',
    '--socket-timeout', '10', '--print', '%(id)s|||%(url)s', target]
  let child = null
  const promise = new Promise((resolve, reject) => {
    child = execFile(bin, args, { timeout: 45000, windowsHide: true, maxBuffer: 1 << 20 }, (err, stdout, stderr) => {
      if (err) {
        // La última línea de stderr dice el motivo real (bot-check, formato, red…).
        const lines = String(stderr || '').trim().split(/\r?\n/).filter(Boolean)
        const why = lines[lines.length - 1] || err.message
        return reject(new Error(why.slice(0, 240)))
      }
      const line = String(stdout).split(/\r?\n/).find((l) => l.includes('|||'))
      if (!line) return resolve({ url: null, id: null })
      const at = line.indexOf('|||')
      const id = line.slice(0, at).trim() || null
      const url = line.slice(at + 3).trim()
      resolve({ url: url.startsWith('https://') ? url : null, id })
    })
  })
  return { promise, kill: () => { try { if (child) child.kill() } catch {} } }
}

/**
 * Pausa las precargas para que un clic de reproducción extraiga en solitario:
 * yt-dlp en paralelo se dispara (2 procesos ≈ 14 s vs 5 s en solitario), así
 * que el clic libera CPU/red y las precargas siguen solas unos segundos después.
 */
let parkTimer = null
function schedulePump(ms) {
  if (parkTimer) return
  parkTimer = setTimeout(() => { parkTimer = null; pump() }, Math.max(50, ms))
}
/** Reencola una precarga detenida conservando su trabajo (la búsqueda ya hecha). */
function park(job, until) {
  job.notBefore = until
  if (!queue.some((j) => j.key === job.key)) queue.push(job)
  schedulePump(until - Date.now() + 100)
}

function makeRoom(selfKey) {
  const until = Date.now() + 5000
  for (const [k, v] of running) {
    if (k === selfKey || v.killed) continue
    // Un clic de reproducción SUPERADO por uno más reciente: ya nadie lo espera.
    if (v.prio === PRIORITY.play && v.seq < playSeq) { v.killed = true; v.kill(); continue }
    // Precargas en marcha: se detienen y reencolan (no se pierden).
    if (v.prio !== PRIORITY.play) { v.killed = true; v.kill(); if (v.job) park(v.job, until) }
  }
  // Las precargas en cola esperan a que el clic termine de arrancar.
  for (const j of queue) if (j.prio !== PRIORITY.play && j.key !== selfKey) j.notBefore = until
  if (queue.some((j) => j.notBefore > Date.now())) schedulePump(until - Date.now() + 100)
}

function pump() {
  queue.sort((a, b) => a.prio - b.prio)
  // Mientras un clic extrae, las precargas esperan: en paralelo solo se retrasan todos.
  let playRunning = false
  for (const v of running.values()) if (!v.killed && v.prio === PRIORITY.play) { playRunning = true; break }
  for (let i = 0; i < queue.length && active < MAX_PARALLEL; ) {
    const job = queue[i]
    // Precarga en pausa (llegó un clic): se salta y se reprograma el arranque.
    if (job.notBefore && job.notBefore > Date.now()) {
      if (!parkTimer) parkTimer = setTimeout(() => { parkTimer = null; pump() }, job.notBefore - Date.now() + 50)
      i++; continue
    }
    // Ya en marcha: se salta.
    if (running.has(job.key)) { i++; continue }
    const prefetching = job.prio !== PRIORITY.play
    if (prefetching && (playRunning || activePrefetch >= MAX_PREFETCH)) { i++; continue }
    queue.splice(i, 1)
    active++
    if (prefetching) activePrefetch++
    const started = Date.now()
    const info = { prio: job.prio, started, kill: () => {}, seq: job.seq || 0, job }
    running.set(job.key, info)
    const work = (async () => {
      // 1) Id del vídeo por HTTP: si se arrancó al encolar, ya suele estar listo.
      let videoId = job.videoId
      let searchMs = 0
      if (!videoId && !info.killed) {
        try {
          if (job.idPromise) {
            videoId = await job.idPromise
            searchMs = job.searchMs || 0
          } else {
            const t0 = Date.now()
            videoId = await searchVideoId(`${job.artist} ${job.title} official audio`, job.expectedMs || 0)
            searchMs = Date.now() - t0
          }
        } catch { videoId = null }
      }
      if (info.killed) return null
      // 2) yt-dlp solo extrae el audio del enlace directo (sin buscar).
      const extract = async (id) => {
        const launcher = runYtdlp(job.artist, job.title, id)
        info.kill = launcher.kill
        try {
          return await launcher.promise
        } catch (error) {
          // Vídeo rechazado (edad restringida, borrado…): no se vuelve a elegir.
          // Un proceso DETENIDO por un clic no cuenta como rechazo.
          if (id && !info.killed) failedIds.add(id)
          throw error
        }
      }
      let res = null
      let extractMs = 0
      if (videoId) {
        try {
          const t0 = Date.now()
          res = await extract(videoId)
          extractMs = Date.now() - t0
        } catch { res = null }
      }
      if (info.killed) return null
      // El vídeo propio no sirvió (o no había): se deja que yt-dlp busque por su cuenta.
      if (!res?.url) {
        try {
          const t0 = Date.now()
          res = await extract(null)
          extractMs += Date.now() - t0
        } catch (error) {
          if (!info.killed) log(`yt-dlp falló (${Date.now() - started} ms): ${String(error && error.message).slice(0, 200)}`)
          return null
        }
      }
      const url = res && res.url
      if (res && res.id) rememberId(job.key, res.id)
      if (url) { cache.set(job.key, { url, until: expiryOf(url), id: res.id }); saveDisk() }
      if (!info.killed) {
        const phases = videoId ? `búsqueda ${searchMs} ms · extracción ${extractMs} ms` : `yt-dlp buscó+extrajo ${extractMs} ms`
        log(`yt-dlp ${Date.now() - started} ms → ${job.artist} - ${job.title}${url ? '' : ' (sin URL)'} (${phases})`)
      }
      return url
    })()
      .catch((error) => {
        if (!info.killed) log(`yt-dlp falló (${Date.now() - started} ms): ${String(error && error.message).slice(0, 200)}`)
        return null
      })
      .finally(() => { active--; if (prefetching) activePrefetch--; if (running.get(job.key) === info) running.delete(job.key); pump() })
    info.promise = work
    // Si el trabajo fue aparcado (llegó un clic), sus esperas pasan al nuevo
    // intento: aquí no se resuelve nada para no devolver un `null` al clic.
    work.then((url) => { if (!queue.includes(job)) job.waiters.forEach((w) => w(url)) })
  }
}

/**
 * URL del mejor audio de una canción.
 * @param {string} artist
 * @param {string} title
 * @param {{ fresh?: boolean, priority?: 'play' | 'next' | 'hover' | 'idle' }} [opts]
 */
function resolveAudio(artist, title, opts = {}) {
  const key = `${artist}|${title}`.toLowerCase()
  const prio = PRIORITY[opts.priority || 'play'] ?? 0
  if (opts.fresh) { const c = cache.get(key); if (c) { c.url = ''; c.until = 0 } }
  const hit = cached(key)
  if (hit) return Promise.resolve(hit)

  // Clic nuevo: la interfaz solo reproduce el último, así que los trabajos de
  // reproducción anteriores ya no esperan nadie. Se descartan y el hueco que
  // ocupaban (o el que van a ocupar) es de esta canción.
  let seq = 0
  if (prio === PRIORITY.play) {
    seq = ++playSeq
    for (let i = queue.length - 1; i >= 0; i--) {
      const j = queue[i]
      if (j.prio === PRIORITY.play && j.key !== key) {
        queue.splice(i, 1)
        j.waiters.forEach((w) => w(null))
      }
    }
  }

  const already = running.get(key)
  if (already && already.promise) {
    if (seq) already.seq = seq
    // El clic ya está resolviendo: se promueve (no lo mata otro clic) y las
    // demás precargas solo lo retrasan.
    if (prio === PRIORITY.play) { already.prio = PRIORITY.play; makeRoom(key) }
    return already.promise
  }
  const waiting = queue.find((j) => j.key === key)
  if (waiting) {
    // Un clic no espera: la canción que ya estaba resolviendo se aparta.
    if (prio === PRIORITY.play) { waiting.prio = PRIORITY.play; waiting.seq = seq; waiting.notBefore = 0; makeRoom(key) }
    else waiting.prio = Math.min(waiting.prio, prio)
    pump()
    return new Promise((r) => waiting.waiters.push(r))
  }
  // Las precargas viejas sobran: se limita la cola para no acumular trabajo.
  if (prio !== PRIORITY.play) {
    const stale = queue.filter((j) => j.prio === prio)
    if (stale.length >= QUEUE_CAP) {
      const drop = stale[0]
      queue.splice(queue.indexOf(drop), 1)
      drop.waiters.forEach((w) => w(null))
    }
  }
  // Libera hueco para el clic: mientras extrae él, las precargas esperan.
  if (prio === PRIORITY.play) makeRoom(key)
  const knownId = (cache.get(key) || {}).id
  return new Promise((resolve) => {
    const job = { key, artist, title, prio, videoId: knownId, seq, expectedMs: opts.durationMs || 0, waiters: [resolve] }
    // La búsqueda se arranca YA, mientras el job espera un hueco: al llegar a
    // la cola suele estar lista y solo queda extraer (~2 s).
    if (!knownId) {
      const t0 = Date.now()
      job.idPromise = searchVideoId(`${artist} ${title} official audio`, opts.durationMs || 0)
      job.idPromise.catch(() => null)
      job.idPromise.then(() => { job.searchMs = Date.now() - t0 })
        .catch(() => {})
    }
    queue.push(job)
    pump()
  })
}

/** ¿Ya está resuelta? (para que la interfaz sepa si sonará al instante). */
function isCached(artist, title) {
  return !!cached(`${artist}|${title}`.toLowerCase())
}

// ---------- búsqueda por HTTP (sin lanzar yt-dlp) ----------
const YT_KEY = 'AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8'
const SEARCH_URL = `https://www.youtube.com/youtubei/v1/search?key=${YT_KEY}&prettyPrint=false`

function parseDuration(text) {
  const parts = String(text || '').split(':').map((n) => parseInt(n, 10))
  if (!parts.length || parts.some((n) => Number.isNaN(n))) return 0
  return parts.reduce((acc, n) => acc * 60 + n, 0) * 1000
}

/** Recorre el JSON de respuesta buscando vídeos (la forma cambia de vez en cuando). */
function videoResults(node, out = [], seen = new Set()) {
  if (!node || typeof node !== 'object' || seen.has(node)) return out
  seen.add(node)
  if (Array.isArray(node)) { for (const v of node) videoResults(v, out, seen); return out }
  if (node.videoRenderer) {
    const v = node.videoRenderer
    out.push({
      id: v.videoId || null,
      dur: parseDuration(v.lengthText && v.lengthText.simpleText),
      title: ((v.title && v.title.runs) || []).map((r) => r.text).join(''),
    })
  }
  for (const v of Object.values(node)) videoResults(v, out, seen)
  return out
}

/**
 * Id del vídeo que más se parece a la canción. En vez de dejar que yt-dlp gaste
 * ~4 s buscando en YouTube, se busca por HTTP (~1 s) y a yt-dlp solo se le pasa
 * el enlace directo (extrae el audio en ~2 s).
 * @param {string} query
 * @param {number} [expectedMs] duración de la canción en el catálogo, para
 *   elegir la versión correcta (oficial, no directo, no recopilación).
 */
async function searchVideoId(query, expectedMs) {
  const res = await fetch(SEARCH_URL, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'X-Goog-Api-Key': YT_KEY,
      'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/140 Safari/537.36',
    },
    body: JSON.stringify({
      context: { client: { clientName: 'WEB', clientVersion: '2.20250310.00.00', hl: 'en', gl: 'US' } },
      query,
    }),
  })
  if (!res.ok) throw new Error(`búsqueda YouTube ${res.status}`)
  const list = videoResults(await res.json())
    .filter((v) => v.id && v.dur > 0 && v.dur <= 20 * 60 * 1000 && !failedIds.has(v.id))
  if (!list.length) return null
  if (expectedMs > 0) {
    // El más parecido en duración (±20 s basta: el catálogo y YouTube cuadran).
    let best = list[0]
    let bestDiff = Math.abs(list[0].dur - expectedMs)
    for (const v of list) {
      const diff = Math.abs(v.dur - expectedMs)
      if (diff < bestDiff) { best = v; bestDiff = diff }
      if (bestDiff <= 20000) break
    }
    return best.id
  }
  return list[0].id
}

/** Vídeos que yt-dlp rechazó (edad restringida, borrados…): no se vuelven a elegir. */
const failedIds = new Set()

module.exports = { resolveAudio, isCached, binaryPath, ytdlpBinary, setLog }
