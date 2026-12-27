// idioma: Rust 2021, arquivo: build.rs, alvo: Windows 11 x64
//! Manifesto embutido: DPI por monitor, comctl32 v6 e execucao elevada
//! (diskpart, dism e bcdedit exigem administrador). Tambem embute o icone do
//! executavel (assets/winboot.ico), o mesmo usado na janela.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/winboot.ico");
    println!("cargo:rerun-if-env-changed=WINBOOT_TESTE_SEM_ADMIN");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let saida = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let manifesto = saida.join("winboot.manifest");
    let rc = saida.join("winboot.rc");
    // O build normal pede elevacao (diskpart, dism, bcdedit). Uma copia de
    // teste visual pode sair sem UAC com WINBOOT_TESTE_SEM_ADMIN=1.
    let elevacao = if env::var("WINBOOT_TESTE_SEM_ADMIN").is_ok() {
        "asInvoker"
    } else {
        "requireAdministrator"
    };
    let icone = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("winboot.ico");

    fs::write(
        &manifesto,
        manifesto_xml().replace("{{ELEVACAO}}", elevacao),
    )
    .expect("manifesto");
    let manifesto_path = manifesto.to_string_lossy().replace('\\', "/");
    let icone_path = icone.to_string_lossy().replace('\\', "/");
    let rc_conteudo = format!("1 24 \"{manifesto_path}\"\n1 ICON \"{icone_path}\"\n");
    fs::write(&rc, rc_conteudo).expect("rc");

    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_required()
        .expect("nao foi possivel embutir manifesto e icone");
}

fn manifesto_xml() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity type="win32" name="WinBoot" version="1.1.3.0" processorArchitecture="*"/>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="{{ELEVACAO}}" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df"/>
    </dependentAssembly>
  </dependency>
</assembly>
"#
    .to_string()
}
