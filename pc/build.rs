fn main() {
    // La misma base de datos que el celular. La clave es la pública de la app.
    println!("cargo:rerun-if-changed=../native/local.properties");
    let conf = std::fs::read_to_string("../native/local.properties").unwrap_or_default();
    for (k, v) in [("supabase.url=", "POP_SUPABASE_URL"), ("supabase.anonKey=", "POP_SUPABASE_KEY")] {
        match conf.lines().find_map(|l| l.trim().strip_prefix(k)) {
            Some(x) => println!("cargo:rustc-env={v}={}", x.replace('\\', "").trim().trim_end_matches('/')),
            None => println!("cargo:warning=sin {k} en native/local.properties: no se podrá entrar con Google"),
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set("ProductName", "PoP Music").set("FileDescription", "PoP Music");
        r.set("CompanyName", "4lexzx").set("LegalCopyright", "4lexzx").set("OriginalFilename", "PoP Music.exe");
        if let Err(e) = r.compile() {
            println!("cargo:warning=icono: {e}");
        }
    }
}
