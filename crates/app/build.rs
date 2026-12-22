fn main() {
    let opciones = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/principal.slint", opciones).expect("la interfaz no compila");
}
