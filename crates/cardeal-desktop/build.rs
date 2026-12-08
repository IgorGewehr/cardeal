//! Embute no `.exe` do Windows o ícone e a identificação do Lunno: é o que o Explorer, o atalho
//! fixado na barra de tarefas e o Gerenciador de Tarefas mostram (o ícone que o `eframe` põe na
//! janela só vale depois que ela abre). Fora do Windows não faz nada.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/marca/lunno.ico");
    // A versão do produto vem do workspace.
    println!("cargo:rerun-if-changed=../../Cargo.toml");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut recurso = winresource::WindowsResource::new();
    recurso
        .set_icon("../../assets/marca/lunno.ico")
        .set("ProductName", "Lunno")
        .set("FileDescription", "Lunno")
        .set("InternalName", "Lunno")
        .set("OriginalFilename", "Lunno.exe")
        // Português (Brasil).
        .set_language(0x0416);
    // Sem o compilador de recursos do SDK do Windows o app funciona igual, só com o ícone
    // genérico no Explorer: em desenvolvimento, avisa em vez de impedir o build. O
    // `cargo xtask empacotar-windows` liga `LUNNO_EXIGIR_ICONE`: o que vai para o cliente não
    // sai sem ícone.
    println!("cargo:rerun-if-env-changed=LUNNO_EXIGIR_ICONE");
    if let Err(e) = recurso.compile() {
        assert!(
            std::env::var_os("LUNNO_EXIGIR_ICONE").is_none(),
            "ícone do .exe não embutido: {e}"
        );
        println!("cargo:warning=ícone do .exe não embutido (falta o SDK do Windows?): {e}");
    }
}
