fn main() {
    println!("cargo:rerun-if-changed=../../assets/icono.ico");
    let mut r = winresource::WindowsResource::new();
    r.set("FileDescription", "Calco: IA").set("ProductName", "Calco");
    if std::path::Path::new("../../assets/icono.ico").exists() {
        r.set_icon("../../assets/icono.ico");
    }
    r.compile().expect("no se pudieron añadir los datos del programa");
}
