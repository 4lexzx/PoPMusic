fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set("ProductName", "PoP Music").set("FileDescription", "PoP Music");
        if let Err(e) = r.compile() {
            println!("cargo:warning=icono: {e}");
        }
    }
}
