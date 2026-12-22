fn main() {
    let opciones = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/principal.slint", opciones).expect("la interfaz no compila");

    println!("cargo:rerun-if-changed=../../assets/icono.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("../../assets/icono.ico");
    r.set("ProductName", "Calco").set("FileDescription", "Calco");
    r.compile().expect("no se pudo poner el icono");
}
