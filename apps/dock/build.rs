fn main() {
    println!("cargo:rerun-if-changed=../../assets/brand/docklume.ico");
    let mut resources = winresource::WindowsResource::new();
    resources.set_icon("../../assets/brand/docklume.ico");
    // Code signing checks that every signed file names the same product.
    resources.set("ProductName", "Docklume");
    resources.set("CompanyName", "Yeasin Arafat Sadiq");
    resources.set("FileDescription", "Docklume — Lightweight Dock for Windows");
    if let Err(error) = resources.compile() {
        // The icon is cosmetic: a missing resource compiler must not block the build.
        println!("cargo:warning=no se pudo incrustar el icono: {error}");
    }
}
