fn main() {
    slint_build::compile("ui/app.slint").expect("interface Slint");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../distribution/windows/ruche.ico")
        .set("ProductName", "Ruche")
        .set("FileDescription", "Ruche")
        .set("LegalCopyright", "Salim Njikam, licence MIT")
        .compile()
        .expect("icône et informations du programme");
}
