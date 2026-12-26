//! Puente con Kotlin (`com.popmusic.app.core.PopCore`).
use crate::audio::{self, Reader};
use jni::{
    JNIEnv,
    objects::{JByteArray, JClass, JIntArray, JShortArray, JString},
    sys::{jboolean, jdouble, jfloat, jint, jlong, jstring},
};
use std::{panic::catch_unwind, path::Path, time::Duration};

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}
/// # Safety
/// `h` viene de `open` y Kotlin no lo usa después de `close`.
unsafe fn reader<'a>(h: jlong) -> Option<&'a Reader> {
    unsafe { (h as *const Reader).as_ref() }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_init(mut env: JNIEnv, _: JClass, dir: JString, limit: jlong, ua: JString) {
    let (dir, ua) = (text(&mut env, &dir), text(&mut env, &ua));
    let _ = catch_unwind(|| audio::init(Path::new(&dir), limit as u64, &ua));
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_open(mut env: JNIEnv, _: JClass, key: JString, pos: jlong) -> jlong {
    let key = text(&mut env, &key);
    Reader::open(&key, pos.max(0) as u64).map(|r| Box::into_raw(Box::new(r)) as jlong).unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_length(_: JNIEnv, _: JClass, h: jlong) -> jlong {
    unsafe { reader(h) }.map_or(audio::FAILED, Reader::len)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_setUrl(mut env: JNIEnv, _: JClass, h: jlong, url: JString) {
    let url = text(&mut env, &url);
    if let Some(r) = unsafe { reader(h) } {
        r.set_url(&url);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_read(env: JNIEnv, _: JClass, h: jlong, out: JByteArray, off: jint, len: jint) -> jint {
    let Some(r) = (unsafe { reader(h) }) else { return audio::FAILED as jint };
    let mut b = [0u8; 16 * 1024];
    let n = (len.max(0) as usize).min(b.len());
    let got = r.read(&mut b[..n]);
    if got > 0 {
        // SAFETY: u8 e i8 tienen la misma representación.
        let s = unsafe { std::slice::from_raw_parts(b.as_ptr().cast::<i8>(), got as usize) };
        if env.set_byte_array_region(&out, off, s).is_err() {
            return audio::FAILED as jint;
        }
    }
    got as jint
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_close(_: JNIEnv, _: JClass, h: jlong) {
    if h != 0 {
        drop(unsafe { Box::from_raw(h as *mut Reader) });
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_ready(mut env: JNIEnv, _: JClass, key: JString) -> jint {
    let key = text(&mut env, &key);
    audio::ready(&key)
}
/// Guarda el principio de una canción; espera hasta `max` ms a que esté.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_prepare(mut env: JNIEnv, _: JClass, key: JString, url: JString, max: jlong) -> jboolean {
    let (key, url) = (text(&mut env, &key), text(&mut env, &url));
    let Ok(s) = audio::song(&key) else { return 0 };
    s.set_url(&url);
    s.prepare();
    s.wait_head(Duration::from_millis(max.max(0) as u64)) as jboolean
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_download(mut env: JNIEnv, _: JClass, key: JString, url: JString) -> jboolean {
    let (key, url) = (text(&mut env, &key), text(&mut env, &url));
    audio::download(&key, &url) as jboolean
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_progress(mut env: JNIEnv, _: JClass, key: JString) -> jfloat {
    let key = text(&mut env, &key);
    audio::progress(&key)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_export(mut env: JNIEnv, _: JClass, key: JString, to: JString) -> jboolean {
    let (key, to) = (text(&mut env, &key), text(&mut env, &to));
    audio::export(&key, Path::new(&to)) as jboolean
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_format(mut env: JNIEnv, _: JClass, key: JString) -> jstring {
    let key = text(&mut env, &key);
    env.new_string(audio::format(&key)).map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_trim(_: JNIEnv, _: JClass) {
    let _ = catch_unwind(audio::trim);
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_blur(env: JNIEnv, _: JClass, px: JIntArray, w: jint, h: jint, r: jint) {
    let (w, h, r) = (w.max(0) as usize, h.max(0) as usize, r.max(0) as usize);
    let mut v = vec![0i32; w * h];
    if v.is_empty() || env.get_int_array_region(&px, 0, &mut v).is_err() {
        return;
    }
    crate::blur::blur(&mut v, w, h, r);
    let _ = env.set_int_array_region(&px, 0, &v);
}
/// Clave con la que la PC y el celular reconocen la misma canción.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_cloudKey(mut env: JNIEnv, _: JClass, title: JString, artist: JString) -> jstring {
    let (title, artist) = (text(&mut env, &title), text(&mut env, &artist));
    let k = catch_unwind(|| crate::text::cloud_key(&title, &artist)).unwrap_or_default();
    env.new_string(k).map_or(std::ptr::null_mut(), |s| s.into_raw())
}
/// Sincroniza la biblioteca con la nube. `ask`: servidor, estado y lo que hay aquí.
/// Devuelve lo que hay que cambiar, o `{"error": …}`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_cloudSync(mut env: JNIEnv, _: JClass, ask: JString) -> jstring {
    let ask = text(&mut env, &ask);
    let out = catch_unwind(|| crate::cloud::sync_json(&ask)).unwrap_or_else(|_| r#"{"error":"No se pudo sincronizar"}"#.into());
    env.new_string(out).map_or(std::ptr::null_mut(), |s| s.into_raw())
}
/// Letra con tiempos por palabra, en JSON. Nulo si no hay.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_lyrics(mut env: JNIEnv, _: JClass, title: JString, artist: JString, ms: jlong, video: JString) -> jstring {
    let (title, artist) = (text(&mut env, &title), text(&mut env, &artist));
    let video = text(&mut env, &video);
    let json = catch_unwind(|| {
        // Los títulos de YouTube traen "Artista - Canción (Official Video)".
        let (artist, title) = crate::text::clean_video_title(&title, &artist);
        let l = crate::net::lyrics_for(&title, &artist, ms as f64, &video);
        (!l.is_empty()).then(|| serde_json::to_string(&l).ok()).flatten()
    });
    json.ok().flatten().and_then(|j| env.new_string(j).ok()).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

// ---------------- letra a tiempo ----------------

/// Bytes seguidos ya guardados desde el principio de la canción.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_prefix(mut env: JNIEnv, _: JClass, key: JString) -> jlong {
    let key = text(&mut env, &key);
    audio::prefix(&key) as jlong
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_earOpen(_: JNIEnv, _: JClass, rate: jint, channels: jint) -> jlong {
    Box::into_raw(Box::new(crate::onset::Ear::new(rate.max(8000) as u32, channels.max(1) as usize))) as jlong
}
/// Le da `n` muestras intercaladas de 16 bits.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_earPush(env: JNIEnv, _: JClass, ear: jlong, pcm: JShortArray, n: jint) {
    let mut v = vec![0i16; n.max(0) as usize];
    if ear != 0 && env.get_short_array_region(&pcm, 0, &mut v).is_ok() {
        // SAFETY: lo creó `earOpen` y solo se suelta en `earClose`.
        let ear = unsafe { &mut *(ear as *mut crate::onset::Ear) };
        ear.push(v.into_iter().map(|x| x as f32 / 32768.0));
    }
}
/// Suelta el oído y devuelve los ms que hay que correr la letra (NaN: no está
/// claro). `lines`: `[{time, text, words, estimated}]`; vacío para solo soltarlo.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_popmusic_app_core_PopCore_earClose(mut env: JNIEnv, _: JClass, ear: jlong, lines: JString) -> jdouble {
    let lines = text(&mut env, &lines);
    if ear == 0 {
        return f64::NAN;
    }
    // SAFETY: lo creó `earOpen` y nadie lo usa ya.
    let ear = unsafe { Box::from_raw(ear as *mut crate::onset::Ear) };
    let l: Vec<crate::types::LyricLine> = serde_json::from_str(&lines).unwrap_or_default();
    catch_unwind(std::panic::AssertUnwindSafe(|| ear.offset(&l))).ok().flatten().unwrap_or(f64::NAN)
}
