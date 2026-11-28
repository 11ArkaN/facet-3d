fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icons/icon.ico");
        res.set("ProductName", "Facet 3D Viewer");
        res.set("FileDescription", "Facet - Native Rust 3D GLB/glTF/FBX Viewer");
        res.set("LegalCopyright", "Facet");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon resource: {e}");
        }
    }
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
}
