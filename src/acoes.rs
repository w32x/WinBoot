// idioma: Rust 2021, arquivo: acoes.rs, alvo: Rust egui/eframe 0.36.2 / Windows 11 x64
//! Backend nativo do WINBOOT: diskpart, DISM, 7-Zip e BCD chamados diretamente.
//! Nenhum arquivo .cmd é usado para executar as operações.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type Resultado<T> = Result<T, String>;

/// `CREATE_NO_WINDOW`: processos de console (dism, diskpart, bcdedit, 7z,
/// powershell) rodam sem abrir janela de terminal sobre o app.
fn ocultar_console(comando: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        comando.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = comando;
}

fn executar(programa: &str, argumentos: &[String]) -> Resultado<String> {
    let mut comando = Command::new(programa);
    comando.args(argumentos);
    ocultar_console(&mut comando);
    let saida = comando
        .output()
        .map_err(|erro| format!("não foi possível executar {}: {}", programa, erro))?;
    let stdout = String::from_utf8_lossy(&saida.stdout).to_string();
    if !saida.status.success() {
        let stderr = String::from_utf8_lossy(&saida.stderr).to_string();
        let detalhe = if stderr.trim().is_empty() {
            &stdout
        } else {
            &stderr
        };
        return Err(format!(
            "{} retornou {}: {}",
            programa,
            saida.status,
            detalhe.trim()
        ));
    }
    Ok(stdout)
}

fn pwsh(script: &str) -> Resultado<String> {
    executar(
        "powershell",
        &[
            "-NoProfile".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-Command".into(),
            script.into(),
        ],
    )
}

fn arquivo_temporario(nome: &str, conteudo: &str) -> Resultado<PathBuf> {
    let caminho = std::env::temp_dir().join(nome);
    fs::write(&caminho, conteudo).map_err(|erro| format!("temp {}: {}", nome, erro))?;
    Ok(caminho)
}

/// Sobe da pasta do executável até encontrar a pasta de dependências.
fn localizar_dependencia(nome: &str) -> Resultado<PathBuf> {
    let exe = std::env::current_exe().map_err(|erro| erro.to_string())?;
    let mut atual = exe.parent().map(|p| p.to_path_buf());
    for _ in 0..6 {
        match atual {
            Some(diretorio) => {
                let candidato = diretorio.join("deps").join(nome);
                if candidato.is_file() {
                    return Ok(candidato);
                }
                atual = diretorio.parent().map(|p| p.to_path_buf());
            }
            None => break,
        }
    }
    let programa = PathBuf::from(r"C:\Program Files\7-Zip").join(nome);
    if programa.is_file() {
        return Ok(programa);
    }
    Err(format!("{} não encontrado na pasta deps", nome))
}

fn unidade(caminho: &str) -> String {
    let texto = caminho.trim();
    let caracteres: Vec<char> = texto.chars().collect();
    if caracteres.len() >= 2 && caracteres[1] == ':' && caracteres[0].is_ascii_alphabetic() {
        format!("{}:", caracteres[0].to_ascii_uppercase())
    } else {
        texto.trim_end_matches('\\').to_string()
    }
}

fn tamanho_mb(caminho: &Path) -> Resultado<u64> {
    let metadata = fs::metadata(caminho).map_err(|erro| erro.to_string())?;
    Ok(metadata.len() / 1024 / 1024)
}

/// Volume fixo com letra, exibido no seletor de discos da interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub letra: String,
    pub rotulo: String,
    pub sistema_arquivos: String,
    pub total_bytes: u64,
    pub livre_bytes: u64,
    pub disco_numero: Option<u32>,
    pub disco_modelo: String,
    /// `true` no volume onde o Windows atual está instalado (`%SystemDrive%`).
    pub sistema: bool,
}

impl Volume {
    pub fn total_gb(&self) -> f64 {
        self.total_bytes as f64 / 1_073_741_824.0
    }

    pub fn livre_gb(&self) -> f64 {
        self.livre_bytes as f64 / 1_073_741_824.0
    }

    /// Fração já ocupada, de 0.0 a 1.0.
    pub fn uso(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            ((self.total_bytes - self.livre_bytes) as f64 / self.total_bytes as f64) as f32
        }
    }
}

/// Volumes fixos lidos direto da API do Windows: `GetLogicalDrives`,
/// `GetDriveTypeW`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW` e, para o
/// disco físico, `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS` e
/// `IOCTL_STORAGE_QUERY_PROPERTY` no handle `\\.\X:`.
#[cfg(windows)]
mod sistema {
    use super::Volume;
    use std::ffi::c_void;
    use std::ptr;

    type Handle = *mut c_void;

    const DRIVE_FIXED: u32 = 3;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
    const STORAGE_DEVICE_PROPERTY: u32 = 0;
    const PROPERTY_STANDARD_QUERY: u32 = 0;
    const FIRMWARE_TYPE_UEFI: u32 = 2;

    #[repr(C)]
    struct ConsultaPropriedade {
        propriedade: u32,
        tipo: u32,
        extra: [u8; 4],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(raiz: *const u16) -> u32;
        fn GetDiskFreeSpaceExW(
            raiz: *const u16,
            livre_chamador: *mut u64,
            total: *mut u64,
            total_livre: *mut u64,
        ) -> i32;
        fn GetVolumeInformationW(
            raiz: *const u16,
            rotulo: *mut u16,
            tam_rotulo: u32,
            serial: *mut u32,
            tam_max: *mut u32,
            flags: *mut u32,
            fs: *mut u16,
            tam_fs: u32,
        ) -> i32;
        fn GetFirmwareType(tipo: *mut u32) -> i32;
        fn CreateFileW(
            nome: *const u16,
            acesso: u32,
            compartilhar: u32,
            seguranca: *mut c_void,
            disposicao: u32,
            flags: u32,
            modelo: Handle,
        ) -> Handle;
        fn DeviceIoControl(
            dispositivo: Handle,
            codigo: u32,
            entrada: *mut c_void,
            tam_entrada: u32,
            saida: *mut c_void,
            tam_saida: u32,
            retornado: *mut u32,
            sobreposta: *mut c_void,
        ) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn SetVolumeLabelW(raiz: *const u16, rotulo: *const u16) -> i32;
    }

    fn utf16(texto: &str) -> Vec<u16> {
        texto.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn de_utf16(buffer: &[u16]) -> String {
        let fim = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..fim])
    }

    /// Normaliza texto devolvido pelo driver: sem controles, sem `|` e com
    /// espaços colapsados.
    pub fn limpar(texto: &str) -> String {
        texto
            .split_whitespace()
            .map(|palavra| {
                palavra
                    .chars()
                    .filter(|c| !c.is_control() && *c != '|')
                    .collect::<String>()
            })
            .filter(|palavra| !palavra.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn rotulo_e_fs(raiz: &[u16]) -> (String, String) {
        let mut rotulo = [0u16; 261];
        let mut fs = [0u16; 64];
        let ok = unsafe {
            GetVolumeInformationW(
                raiz.as_ptr(),
                rotulo.as_mut_ptr(),
                rotulo.len() as u32,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            (String::new(), String::new())
        } else {
            (limpar(&de_utf16(&rotulo)), limpar(&de_utf16(&fs)))
        }
    }

    /// Letras dos volumes fixos montados agora (ex.: `["C:"]`).
    pub fn letras_fixas() -> Vec<String> {
        let mascara = unsafe { GetLogicalDrives() };
        let mut letras = Vec::new();
        for indice in 0..26u32 {
            if mascara & (1 << indice) == 0 {
                continue;
            }
            let letra = format!("{}:", (b'A' + indice as u8) as char);
            let raiz = utf16(&format!("{}\\", letra));
            if unsafe { GetDriveTypeW(raiz.as_ptr()) } == DRIVE_FIXED {
                letras.push(letra);
            }
        }
        letras
    }

    /// Letra de um volume fixo com o rótulo dado que não estava em `antes`:
    /// identifica a partição recém-criada mesmo que já exista outra com o
    /// mesmo rótulo (de uma execução anterior do WinBoot).
    pub fn letra_nova_com_rotulo(antes: &[String], rotulo: &str) -> Option<String> {
        for letra in letras_fixas() {
            if antes.iter().any(|existente| existente == &letra) {
                continue;
            }
            let raiz = utf16(&format!("{}\\", letra));
            let (nome, _) = rotulo_e_fs(&raiz);
            if nome.eq_ignore_ascii_case(rotulo) {
                return Some(letra);
            }
        }
        None
    }

    pub fn firmware() -> &'static str {
        let mut tipo = 0u32;
        let ok = unsafe { GetFirmwareType(&mut tipo) };
        if ok != 0 && tipo == FIRMWARE_TYPE_UEFI {
            "winload.efi"
        } else {
            "winload.exe"
        }
    }

    pub fn definir_rotulo(letra: &str, rotulo: &str) -> bool {
        let raiz = utf16(&format!("{}\\", letra));
        let texto = utf16(rotulo);
        unsafe { SetVolumeLabelW(raiz.as_ptr(), texto.as_ptr()) != 0 }
    }

    fn abrir_volume(letra: &str) -> Option<Handle> {
        let nome = utf16(&format!("\\\\.\\{}", letra));
        let handle = unsafe {
            CreateFileW(
                nome.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null_mut(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle.is_null() || handle == usize::MAX as Handle {
            None
        } else {
            Some(handle)
        }
    }

    fn disco_do_handle(handle: Handle) -> Option<u32> {
        let mut bytes = [0u8; 256];
        let mut retorno = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                ptr::null_mut(),
                0,
                bytes.as_mut_ptr() as *mut c_void,
                bytes.len() as u32,
                &mut retorno,
                ptr::null_mut(),
            )
        };
        if ok == 0 || retorno < 12 {
            return None;
        }
        let quantidade = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
        if quantidade == 0 {
            return None;
        }
        // DISK_EXTENT fica no offset 8: NumberOfDiskExtents (4) + padding (4).
        Some(u32::from_le_bytes(bytes[8..12].try_into().ok()?))
    }

    fn texto_no_buffer(bytes: &[u8], offset: u32) -> String {
        let inicio = offset as usize;
        if inicio == 0 || inicio >= bytes.len() {
            return String::new();
        }
        let resto = &bytes[inicio..];
        let fim = resto.iter().position(|&b| b == 0).unwrap_or(resto.len());
        limpar(&String::from_utf8_lossy(&resto[..fim]))
    }

    fn modelo_do_handle(handle: Handle) -> String {
        let consulta = ConsultaPropriedade {
            propriedade: STORAGE_DEVICE_PROPERTY,
            tipo: PROPERTY_STANDARD_QUERY,
            extra: [0; 4],
        };
        let mut bytes = [0u8; 1024];
        let mut retorno = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                &consulta as *const ConsultaPropriedade as *mut c_void,
                std::mem::size_of::<ConsultaPropriedade>() as u32,
                bytes.as_mut_ptr() as *mut c_void,
                bytes.len() as u32,
                &mut retorno,
                ptr::null_mut(),
            )
        };
        if ok == 0 || retorno < 36 {
            return String::new();
        }
        let bytes = &bytes[..retorno as usize];
        let ler = |offset: usize| {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        // STORAGE_DEVICE_DESCRIPTOR: VendorIdOffset (12), ProductIdOffset (16).
        let produto = texto_no_buffer(bytes, ler(16));
        if !produto.is_empty() {
            produto
        } else {
            texto_no_buffer(bytes, ler(12))
        }
    }

    pub fn listar_volumes() -> Vec<Volume> {
        let sistema = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into())
            .to_ascii_uppercase();
        let mascara = unsafe { GetLogicalDrives() };
        let mut volumes = Vec::new();
        for indice in 0..26u32 {
            if mascara & (1 << indice) == 0 {
                continue;
            }
            let letra = format!("{}:", (b'A' + indice as u8) as char);
            let raiz = utf16(&format!("{}\\", letra));
            if unsafe { GetDriveTypeW(raiz.as_ptr()) } != DRIVE_FIXED {
                continue;
            }
            let mut para_chamador = 0u64;
            let mut total = 0u64;
            let mut livre = 0u64;
            let ok = unsafe {
                GetDiskFreeSpaceExW(raiz.as_ptr(), &mut para_chamador, &mut total, &mut livre)
            };
            if ok == 0 {
                continue;
            }
            let (rotulo, sistema_arquivos) = rotulo_e_fs(&raiz);
            let mut disco_numero = None;
            let mut disco_modelo = String::new();
            if let Some(handle) = abrir_volume(&letra) {
                disco_numero = disco_do_handle(handle);
                disco_modelo = modelo_do_handle(handle);
                unsafe {
                    CloseHandle(handle);
                }
            }
            volumes.push(Volume {
                letra: letra.clone(),
                rotulo,
                sistema_arquivos,
                total_bytes: total,
                livre_bytes: livre.min(total),
                disco_numero,
                disco_modelo,
                sistema: letra == sistema,
            });
        }
        volumes.sort_by(|a, b| a.letra.cmp(&b.letra));
        volumes
    }

    #[cfg(test)]
    mod testes {
        use super::*;

        #[test]
        fn texto_do_buffer_no_offset() {
            let mut bytes = vec![0u8; 64];
            let texto = b"WD PC SN5000S\0";
            bytes[16..16 + texto.len()].copy_from_slice(texto);
            assert_eq!(texto_no_buffer(&bytes, 16), "WD PC SN5000S");
            assert_eq!(texto_no_buffer(&bytes, 0), "");
            assert_eq!(texto_no_buffer(&bytes, 200), "");
        }

        #[test]
        fn limpa_controle_e_espacos() {
            assert_eq!(limpar("  WD   PC\tSN5000S | 512G  "), "WD PC SN5000S 512G");
        }
    }
}

/// Lista os volumes fixos com letra: espaço, sistema de arquivos, disco físico
/// (número e modelo) e o volume onde o Windows atual está instalado.
pub fn listar_volumes() -> Resultado<Vec<Volume>> {
    #[cfg(windows)]
    {
        Ok(sistema::listar_volumes())
    }
    #[cfg(not(windows))]
    {
        Err("consulta de volumes só existe no Windows".into())
    }
}

fn firmware() -> &'static str {
    #[cfg(windows)]
    {
        sistema::firmware()
    }
    #[cfg(not(windows))]
    {
        "winload.exe"
    }
}

fn guid(texto: &str) -> Resultado<String> {
    if let (Some(inicio), Some(fim)) = (texto.find('{'), texto.find('}')) {
        if fim > inicio {
            return Ok(texto[inicio..=fim].to_string());
        }
    }
    Err(format!("GUID não encontrado na saída: {}", texto.trim()))
}

fn diskpart(linhas: &str) -> Resultado<()> {
    let script = arquivo_temporario("winboot_diskpart.txt", linhas)?;
    executar(
        "diskpart",
        &["/s".into(), script.to_string_lossy().to_string()],
    )?;
    let _ = fs::remove_file(script);
    Ok(())
}

fn letras_fixas() -> Vec<String> {
    #[cfg(windows)]
    {
        sistema::letras_fixas()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn letra_nova_com_rotulo(antes: &[String], rotulo: &str) -> Resultado<String> {
    #[cfg(windows)]
    if let Some(letra) = sistema::letra_nova_com_rotulo(antes, rotulo) {
        return Ok(letra);
    }
    let _ = (antes, rotulo);
    Err(format!("nenhum volume fixo novo com o rótulo {}", rotulo))
}

fn definir_rotulo(letra: &str, rotulo: &str) -> bool {
    #[cfg(windows)]
    {
        !rotulo.is_empty() && sistema::definir_rotulo(letra, rotulo)
    }
    #[cfg(not(windows))]
    {
        let _ = (letra, rotulo);
        false
    }
}

/// Metadados da imagem lidos de `dism /Get-ImageInfo /index:1`.
#[derive(Default)]
struct ImagemInfo {
    nome: String,
    versao: String,
    arquitetura: String,
}

/// Lê nome, versão e arquitetura do índice 1. O DISM moderno imprime
/// `Name : Windows 11 Pro` (espaço antes dos dois-pontos), e o `Version` do
/// cabeçalho da ferramenta vem antes de `Index`; por isso só conta depois de
/// `Index : 1`.
fn parse_informacoes_imagem(texto: &str) -> ImagemInfo {
    let mut info = ImagemInfo::default();
    let mut na_imagem = false;
    for linha in texto.lines() {
        let Some((chave, valor)) = linha.trim().split_once(':') else {
            continue;
        };
        let chave = chave.trim().to_ascii_lowercase();
        let valor = valor.trim().to_string();
        if chave == "index" {
            na_imagem = true;
            continue;
        }
        if !na_imagem {
            continue;
        }
        match chave.as_str() {
            "name" if info.nome.is_empty() => info.nome = valor,
            "version" if info.versao.is_empty() => info.versao = valor,
            "architecture" if info.arquitetura.is_empty() => info.arquitetura = valor,
            _ => {}
        }
    }
    info
}

fn informacoes_imagem(caminho: &Path) -> ImagemInfo {
    let texto = executar(
        "dism",
        &[
            "/English".into(),
            "/Get-ImageInfo".into(),
            format!("/ImageFile:{}", caminho.display()),
            "/index:1".into(),
        ],
    )
    .unwrap_or_default();
    parse_informacoes_imagem(&texto)
}

/// Argumentos de `dism /Apply-Image`. `destino` é a letra com dois-pontos
/// (`D:`) e `/ApplyDir` exige exatamente uma barra depois deles: `D:\`.
fn argumentos_apply(arquivo: &str, swm: bool, destino: &str) -> Vec<String> {
    let mut argumentos = vec![
        "/Apply-Image".to_string(),
        format!("/ImageFile:{}", arquivo),
    ];
    if swm {
        let entrada = Path::new(arquivo);
        let padrao = format!(
            "{}\\{}*.swm",
            entrada.parent().unwrap_or(Path::new(".")).display(),
            entrada.file_stem().unwrap_or_default().to_string_lossy()
        );
        argumentos.push(format!("/SWMFile:{}", padrao));
    }
    argumentos.push("/Index:1".into());
    argumentos.push(format!("/ApplyDir:{}\\", destino.trim_end_matches('\\')));
    argumentos
}

/// Rótulo do volume no formato do `winboot.cmd`: as duas primeiras palavras do
/// nome da edição ("Windows 11 Pro" vira "Windows 11"), no máximo 32 caracteres.
fn rotulo_curto(nome: &str) -> String {
    nome.split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(32)
        .collect()
}

/// O Windows Setup só lê `Autounattend.xml` na raiz da mídia. Grava com esse
/// nome tanto o XML gerado quanto o escolhido na interface.
const AUTOUNATTEND: &str = "Autounattend.xml";

/// Grava o XML do usuário por último: a ISO já foi extraída e nada mais o sobrescreve.
fn copiar_unattend(letra: &str, origem: Option<&str>) -> Resultado<()> {
    if let Some(caminho) = origem {
        let destino = format!("{}\\{}", letra, AUTOUNATTEND);
        fs::copy(caminho, &destino).map_err(|erro| format!("unattend personalizado: {}", erro))?;
    }
    Ok(())
}

fn gravar_unattend(letra: &str, arquitetura: &str) -> Resultado<()> {
    let arco = match arquitetura.trim().to_ascii_lowercase().as_str() {
        "x86" => "x86",
        "" if cfg!(target_arch = "x86") => "x86",
        _ => "amd64",
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-Setup" processorArchitecture="{0}" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <UserData><AcceptEula>true</AcceptEula></UserData>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Deployment" processorArchitecture="{0}" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\System\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>2</Order><Path>reg add HKLM\System\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>3</Order><Path>reg add HKLM\System\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>4</Order><Path>reg add HKLM\System\Setup\LabConfig /v BypassStorageCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>5</Order><Path>reg add HKLM\System\Setup\LabConfig /v BypassCPUCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>6</Order><Path>reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>7</Order><Path>reg add HKLM\SYSTEM\CurrentControlSet\Control\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add"><Order>8</Order><Path>reg add HKLM\SYSTEM\CurrentControlSet\Control\FileSystem /v LongPathsEnabled /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
</unattend>
"#,
        arco
    );
    fs::write(format!("{}\\{}", letra, AUTOUNATTEND), xml)
        .map_err(|erro| format!("{}: {}", AUTOUNATTEND, erro))
}

/// Valor do elemento `device`/`osdevice` para o boot por RAMDISK, no formato
/// de `winboot.cmd`: `[E:]\sources\boot.wim,{ramdiskoptions}` (um único
/// sufixo, sem repetir `{ramdiskoptions}`).
fn ramdisk_de(letra: &str) -> String {
    format!("[{}]\\sources\\boot.wim,{{ramdiskoptions}}", letra)
}

/// Descrição da entrada de boot, igual à do `winboot.cmd`.
fn descricao_bcd(modo: &str) -> &'static str {
    if modo == "R" {
        "Imagem de Recuperação"
    } else {
        "Instalação do Windows"
    }
}

fn extrair(sete: &Path, arquivo: &Path, destino: &str) -> Resultado<()> {
    let sete_texto = sete.to_string_lossy().to_string();
    let arquivo_texto = arquivo.to_string_lossy().to_string();
    executar(
        &sete_texto,
        &[
            "x".into(),
            "-y".into(),
            arquivo_texto,
            format!("-o{}\\", destino),
            "-bso0".into(),
            "-bsp0".into(),
        ],
    )?;
    Ok(())
}

fn configurar_bcd_ramdisk(letra: &str, nome: &str) -> Resultado<String> {
    // {ramdiskoptions} costuma já existir de execuções anteriores; nesse caso
    // /create falha e os /set abaixo redefinem os dois valores.
    let _ = executar(
        "bcdedit",
        &[
            "/create".into(),
            "{ramdiskoptions}".into(),
            "/d".into(),
            nome.into(),
        ],
    );
    executar(
        "bcdedit",
        &[
            "/set".into(),
            "{ramdiskoptions}".into(),
            "ramdisksdidevice".into(),
            format!("partition={}", letra),
        ],
    )?;
    executar(
        "bcdedit",
        &[
            "/set".into(),
            "{ramdiskoptions}".into(),
            "ramdisksdipath".into(),
            r"\boot\boot.sdi".into(),
        ],
    )?;
    let saida = executar(
        "bcdedit",
        &[
            "/create".into(),
            "/d".into(),
            nome.into(),
            "/application".into(),
            "OSLOADER".into(),
        ],
    )?;
    let identificador = guid(&saida)?;
    let resultado = (|| -> Resultado<()> {
        for (chave, valor) in [
            ("device", format!("ramdisk={}", ramdisk_de(letra))),
            ("path", format!("\\Windows\\System32\\{}", firmware())),
            ("osdevice", format!("ramdisk={}", ramdisk_de(letra))),
            ("systemroot", r"\Windows".into()),
            ("winpe", "yes".into()),
            ("detecthal", "yes".into()),
        ] {
            executar(
                "bcdedit",
                &["/set".into(), identificador.clone(), chave.into(), valor],
            )?;
        }
        executar(
            "bcdedit",
            &[
                "/displayorder".into(),
                identificador.clone(),
                "/addlast".into(),
            ],
        )?;
        executar("bcdedit", &["/timeout".into(), "30".into()])?;
        Ok(())
    })();
    if let Err(erro) = resultado {
        // Não deixa entrada OSLOADER pela metade no BCD se algum /set falhar.
        let _ = executar(
            "bcdedit",
            &["/delete".into(), identificador.clone(), "/f".into()],
        );
        return Err(erro);
    }
    Ok(identificador)
}

/// Opção 1 do WINBOOT: reduz a partição, prepara WinPE/recuperação e registra o boot.
pub fn criar(modo: &str, particao: &str, iso: &str, unattend: Option<&str>) -> Resultado<String> {
    let imagem = Path::new(iso);
    if !imagem.is_file() {
        return Err(format!("ISO não encontrada: {}", iso));
    }
    let origem = unidade(particao);
    let tamanho = tamanho_mb(imagem)?;
    let (minimo, desejado) = if modo == "R" {
        (28896u64, 33024u64)
    } else {
        (tamanho + 6144, tamanho + 8192)
    };

    let antes = letras_fixas();
    diskpart(&format!(
        "select volume {}\nshrink desired={} minimum={}\ncreate partition primary\nformat quick fs=NTFS label=\"WinBoot\"\nassign\nexit\n",
        origem, desejado, minimo
    ))?;
    // Só aceita a letra que surgiu agora: uma partição WinBoot antiga não confunde.
    let letra = letra_nova_com_rotulo(&antes, "WinBoot")?;

    let sete = localizar_dependencia("7z.exe")?;
    extrair(&sete, imagem, &letra)?;
    let dism = localizar_dependencia("dism.7z")?;
    extrair(&sete, &dism, &letra)?;

    let fontes_texto = format!("{}\\sources", letra);
    let fontes = Path::new(&fontes_texto);
    let imagem_instalacao = ["install.esd", "install.wim", "install.swm"]
        .iter()
        .map(|nome| fontes.join(nome))
        .find(|caminho| caminho.is_file());

    fs::create_dir_all(format!("{}\\drives", letra))
        .map_err(|erro| format!("pasta drives: {}", erro))?;
    let _ = executar(
        "dism",
        &[
            "/online".into(),
            "/export-driver".into(),
            format!("/destination:{}\\drives", letra),
        ],
    );
    fs::write(
        format!("{}\\sources\\ei.cfg", letra),
        "[Channel]\n_Default\n[VL]\n0\n",
    )
    .map_err(|erro| format!("ei.cfg: {}", erro))?;

    let boot_wim = PathBuf::from(format!("{}\\sources\\boot.wim", letra));
    if !boot_wim.is_file() {
        return Err(format!(
            "imagem sem sources\\boot.wim em {}: ISO não suportada ou extração incompleta",
            letra
        ));
    }

    if let Some(caminho) = &imagem_instalacao {
        let info = informacoes_imagem(caminho);
        gravar_unattend(&letra, &info.arquitetura)?;
        let _ = (info.versao, imagem_instalacao);
    } else {
        gravar_unattend(&letra, "amd64")?;
    }
    copiar_unattend(&letra, unattend)?;

    let identificador = configurar_bcd_ramdisk(&letra, descricao_bcd(modo))?;
    Ok(format!(
        "Unidade {} preparada. Entrada BCD {} registrada.",
        letra, identificador
    ))
}

fn montar_iso(caminho: &Path) -> Resultado<String> {
    let texto = caminho.to_string_lossy().replace('\'', "''");
    let script = format!(
        "(Mount-DiskImage -ImagePath '{}' -PassThru | Get-Volume).DriveLetter",
        texto
    );
    let texto = pwsh(&script)?;
    let letra = texto.trim().chars().next().ok_or("ISO não montou")?;
    Ok(format!("{}:", letra.to_ascii_uppercase()))
}

fn desmontar_iso(caminho: &Path) {
    let texto = caminho.to_string_lossy().replace('\'', "''");
    let _ = pwsh(&format!("Dismount-DiskImage -ImagePath '{}'", texto));
}

/// Opção 2 do WINBOOT: aplica a imagem em outra partição e cria a entrada de boot.
pub fn instalar(particao: &str, imagem: &str, unattend: Option<&str>) -> Resultado<String> {
    let origem = Path::new(imagem);
    if !origem.is_file() {
        return Err(format!("Imagem não encontrada: {}", imagem));
    }
    let destino = unidade(particao);
    let iso_montada = if origem
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("iso"))
        == Some(true)
    {
        Some(montar_iso(origem)?)
    } else {
        None
    };

    let resultado = (|| -> Resultado<String> {
        let (arquivo, swm) = match &iso_montada {
            Some(letra) => {
                let fontes = format!("{}\\sources", letra);
                let escolhido = ["install.esd", "install.wim", "install.swm"]
                    .iter()
                    .map(|nome| Path::new(&fontes).join(nome))
                    .find(|caminho| caminho.is_file())
                    .ok_or("ISO não contém install.wim/esd/swm")?;
                let swm = escolhido
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("swm"))
                    .unwrap_or(false);
                (escolhido.to_string_lossy().to_string(), swm)
            }
            None => (imagem.to_string(), false),
        };

        let argumentos = argumentos_apply(&arquivo, swm, &destino);
        executar("dism", &argumentos)?;
        copiar_unattend(&destino, unattend)?;

        let info = informacoes_imagem(Path::new(&arquivo));
        let titulo = if info.nome.is_empty() {
            "Windows".to_string()
        } else {
            info.nome.clone()
        };
        let saida = executar(
            "bcdedit",
            &[
                "/create".into(),
                "/d".into(),
                titulo.clone(),
                "/application".into(),
                "OSLOADER".into(),
            ],
        )?;
        let identificador = guid(&saida)?;
        let configurado = (|| -> Resultado<()> {
            for (chave, valor) in [
                ("device", format!("partition={}", destino)),
                ("path", format!("\\Windows\\System32\\{}", firmware())),
                ("osdevice", format!("partition={}", destino)),
                ("systemroot", r"\Windows".into()),
            ] {
                executar(
                    "bcdedit",
                    &["/set".into(), identificador.clone(), chave.into(), valor],
                )?;
            }
            executar(
                "bcdedit",
                &[
                    "/displayorder".into(),
                    identificador.clone(),
                    "/addlast".into(),
                ],
            )?;
            executar("bcdedit", &["/timeout".into(), "30".into()])?;
            Ok(())
        })();
        if let Err(erro) = configurado {
            let _ = executar(
                "bcdedit",
                &["/delete".into(), identificador.clone(), "/f".into()],
            );
            return Err(erro);
        }
        definir_rotulo(&destino, &rotulo_curto(&titulo));
        Ok(format!(
            "Windows aplicado em {}. Entrada BCD {} registrada ({}).",
            destino, identificador, titulo
        ))
    })();

    if let Some(caminho) = &iso_montada {
        desmontar_iso(Path::new(caminho));
    }
    resultado
}

/// Opção 4 do WINBOOT: atualiza o Windows instalado com a ISO escolhida.
pub fn atualizar(iso: &str) -> Resultado<String> {
    let imagem = Path::new(iso);
    if !imagem.is_file() {
        return Err(format!("ISO não encontrada: {}", iso));
    }
    let letra = montar_iso(imagem)?;
    let resultado = (|| -> Resultado<String> {
        let possibilidades = [
            format!("{}\\sources\\setupprep.exe", letra),
            format!("{}\\setup.exe", letra),
            format!("{}\\sources\\setup.exe", letra),
        ];
        let setup = possibilidades
            .iter()
            .find(|caminho| Path::new(caminho).is_file())
            .ok_or("ISO não contém setup.exe")?
            .clone();

        executar(
            "reg",
            &[
                "delete".into(),
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\CompatMarkers"
                    .into(),
                "/f".into(),
            ],
        )
        .ok();
        executar(
            "reg",
            &[
                "delete".into(),
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Shared".into(),
                "/f".into(),
            ],
        )
        .ok();
        executar("reg", &["delete".into(), r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\TargetVersionUpgradeExperienceIndicators".into(), "/f".into()]).ok();
        executar(
            "reg",
            &[
                "add".into(),
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\HwReqChk".into(),
                "/v".into(),
                "HwReqChkVars".into(),
                "/t".into(),
                "REG_MULTI_SZ".into(),
                "/s".into(),
                ",".into(),
                "/d".into(),
                "SQ_SecureBootCapable=TRUE,SQ_SecureBootEnabled=TRUE,SQ_TpmVersion=2,SQ_RamMB=8192"
                    .into(),
                "/f".into(),
            ],
        )?;
        executar(
            "reg",
            &[
                "add".into(),
                r"HKLM\SYSTEM\Setup\MoSetup".into(),
                "/v".into(),
                "AllowUpgradesWithUnsupportedTPMOrCPU".into(),
                "/t".into(),
                "REG_DWORD".into(),
                "/d".into(),
                "1".into(),
                "/f".into(),
            ],
        )?;

        let status = Command::new(&setup)
            .status()
            .map_err(|erro| format!("setup: {}", erro))?;
        let _ = executar(
            "powershell",
            &[
                "-NoProfile".into(),
                "-Command".into(),
                "Remove-Item -LiteralPath 'C:\\$WINDOWS.~BT' -Recurse -Force -ErrorAction SilentlyContinue".into(),
            ],
        );
        Ok(format!("Setup concluído com status {}.", status))
    })();
    desmontar_iso(Path::new(imagem));
    resultado
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ramdisk_igual_ao_cmd() {
        let valor = ramdisk_de("E:");
        assert_eq!(valor, r"[E:]\sources\boot.wim,{ramdiskoptions}");
        assert_eq!(valor.matches("{ramdiskoptions}").count(), 1);
    }

    #[test]
    fn descricao_segue_o_modo() {
        assert_eq!(descricao_bcd("R"), "Imagem de Recuperação");
        assert_eq!(descricao_bcd("I"), "Instalação do Windows");
        assert_eq!(descricao_bcd("A"), "Instalação do Windows");
    }

    #[test]
    fn unidade_normaliza_letra() {
        assert_eq!(unidade("c:\\"), "C:");
        assert_eq!(unidade("E:"), "E:");
    }

    #[test]
    fn applydir_tem_uma_barra() {
        let argumentos = argumentos_apply("D:\\sources\\install.wim", false, "C:");
        assert!(argumentos.contains(&"/ApplyDir:C:\\".to_string()));
        assert!(!argumentos.iter().any(|arg| arg.contains("::")));
        assert!(argumentos.contains(&"/ImageFile:D:\\sources\\install.wim".to_string()));
        assert!(argumentos.contains(&"/Index:1".to_string()));
        assert!(!argumentos.iter().any(|arg| arg.starts_with("/SWMFile:")));

        let swm = argumentos_apply("D:\\sources\\install.swm", true, "D:");
        assert!(swm.contains(&"/SWMFile:D:\\sources\\install*.swm".to_string()));
        assert!(swm.contains(&"/ApplyDir:D:\\".to_string()));

        // Destino já com barra não duplica a barra.
        let com_barra = argumentos_apply("E:\\x.wim", false, "F:\\");
        assert!(com_barra.contains(&"/ApplyDir:F:\\".to_string()));
    }

    #[test]
    fn dism_moderno_parseia_nome_versao_arquitetura() {
        let saida = "Deployment Image Servicing and Management tool\r\n\
Version: 10.0.19041.3636\r\n\
\r\n\
Details for image : D:\\sources\\install.wim\r\n\
\r\n\
Index : 1\r\n\
Name : Windows 10 Pro\r\n\
Description : Windows 10 Pro\r\n\
Size : 4,690,604,140 bytes\r\n\
\r\n\
WIM Bootable : No\r\n\
Architecture : x64\r\n\
Hal : acpiapic\r\n\
Version : 10.0.19041\r\n\
Edition : Professional\r\n";
        let info = parse_informacoes_imagem(saida);
        assert_eq!(info.nome, "Windows 10 Pro");
        // Nao pega o Version do cabecalho do proprio DISM.
        assert_eq!(info.versao, "10.0.19041");
        assert_eq!(info.arquitetura, "x64");
        assert_eq!(rotulo_curto(&info.nome), "Windows 10");
    }

    #[test]
    fn parse_informacoes_imagem_vazia() {
        let info = parse_informacoes_imagem("Error: 740\r\n");
        assert!(info.nome.is_empty());
        assert!(info.versao.is_empty());
        assert!(info.arquitetura.is_empty());
    }

    #[test]
    fn rotulo_curto_usa_duas_palavras() {
        assert_eq!(rotulo_curto("Windows 11 Pro"), "Windows 11");
        assert_eq!(rotulo_curto("Windows 11"), "Windows 11");
        assert_eq!(rotulo_curto("  "), "");
    }

    #[test]
    fn firmware_no_sistema() {
        let valor = firmware();
        println!("firmware: {}", valor);
        assert!(valor == "winload.efi" || valor == "winload.exe");
    }

    #[test]
    fn executar_captura_saida() {
        let saida = executar("cmd", &["/C".into(), "echo winboot".into()]).expect("cmd");
        assert!(saida.to_ascii_lowercase().contains("winboot"));
    }

    #[test]
    #[ignore]
    fn montar_iso_real() {
        let Ok(caminho) = std::env::var("WINBOOT_ISO_TESTE") else {
            return;
        };
        let caminho = Path::new(&caminho);
        if !caminho.is_file() {
            return;
        }
        let letra = montar_iso(caminho).expect("montar ISO");
        println!("ISO montada em {}", letra);
        let tem_imagem = ["install.wim", "install.esd", "install.swm"]
            .iter()
            .any(|nome| Path::new(&format!("{}\\sources\\{}", letra, nome)).is_file());
        desmontar_iso(caminho);
        assert!(tem_imagem, "ISO sem install.wim/esd/swm em sources");
    }

    #[test]
    #[ignore]
    fn listar_volumes_real() {
        let volumes = listar_volumes().expect("consulta de volumes");
        assert!(!volumes.is_empty());
        assert!(!letras_fixas().is_empty());
        assert!(letra_nova_com_rotulo(&[], "rotulo-que-nao-existe").is_err());
        for v in &volumes {
            println!(
                "{} rotulo={:?} fs={} disco={:?} modelo={:?} sistema={} {:.1} GB livres de {:.1} GB",
                v.letra, v.rotulo, v.sistema_arquivos, v.disco_numero, v.disco_modelo,
                v.sistema, v.livre_gb(), v.total_gb()
            );
        }
    }
}
