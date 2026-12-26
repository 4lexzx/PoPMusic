//! Motor nativo de PoP Music para Android.
//! `audio`: descarga por trozos con caché en disco. `lyrics` y compañía son
//! exactamente los mismos archivos que usa la app de PC.
#![allow(dead_code)]

pub mod audio;
mod android;
pub mod blur;
#[path = "../../../pc/src/cloud.rs"]
pub mod cloud;
#[path = "../../../pc/src/lyrics.rs"]
pub mod lyrics;
#[path = "../../../pc/src/net.rs"]
pub mod net;
#[path = "../../../pc/src/onset.rs"]
pub mod onset;
#[path = "../../../pc/src/text.rs"]
pub mod text;
#[path = "../../../pc/src/types.rs"]
pub mod types;
