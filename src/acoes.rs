// idioma: Rust 2021, arquivo: acoes.rs, alvo: Rust egui/eframe 0.36.2 / Windows 11 x64
//! Backend nativo do WINBOOT: diskpart, DISM, 7-Zip e BCD chamados diretamente.
//! Nenhum arquivo .cmd é usado para executar as operações.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type Resultado<T> = Result<T, String>;

fn executar(programa: &str, argumentos: &[String]) -> Resultado<String> {
    let saida = Command::new(programa)
        .args(argumentos)
        .output()
        .map_err(|erro| format!("não foi possível executar {}: {}", programa, erro))?;
    let stdout = String::from_utf8_lossy(&saida.stdout).to_string();
    if !saida.status.success() {
        let stderr = String::from_utf8_lossy(&saida.stderr).to_string();
        let detalhe = if stderr.trim().is_empty() { &stdout } else { &stderr };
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

/// Lê as linhas `letra|rótulo|fs|total|livre|disco|modelo|sistema`
/// produzidas pelo script de `listar_volumes`.
fn parse_volumes(texto: &str) -> Vec<Volume> {
    let mut volumes = Vec::new();
    for linha in texto.lines() {
        let linha = linha.trim();
        if linha.is_empty() {
            continue;
        }
        let campos: Vec<&str> = linha.split('|').collect();
        if campos.len() < 8 {
            continue;
        }
        let letra = campos[0].trim().to_ascii_uppercase();
        if letra.len() != 2 || !letra.ends_with(':') || !letra.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        let total = campos[3].trim().parse::<u64>().unwrap_or(0);
        let livre = campos[4].trim().parse::<u64>().unwrap_or(0).min(total);
        volumes.push(Volume {
            letra,
            rotulo: campos[1].trim().to_string(),
            sistema_arquivos: campos[2].trim().to_string(),
            total_bytes: total,
            livre_bytes: livre,
            disco_numero: campos[5].trim().parse::<u32>().ok(),
            disco_modelo: campos[6].trim().to_string(),
            sistema: campos[7].trim().eq_ignore_ascii_case("true"),
        });
    }
    volumes.sort_by(|a, b| a.letra.cmp(&b.letra));
    volumes
}

/// Lista os volumes fixos com letra: espaço, sistema de arquivos, disco físico
/// (número e modelo) e o volume onde o Windows atual está instalado.
pub fn listar_volumes() -> Resultado<Vec<Volume>> {
    let script = r#"$sys = $env:SystemDrive; Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { $ld = $_; $part = $null; $disco = $null; try { $part = Get-CimAssociatedInstance -InputObject $ld -ResultClassName Win32_DiskPartition -ErrorAction Stop | Select-Object -First 1; if ($part) { $disco = Get-CimAssociatedInstance -InputObject $part -ResultClassName Win32_DiskDrive -ErrorAction Stop | Select-Object -First 1 } } catch {}; $modelo = ''; $num = ''; if ($disco) { $modelo = ($disco.Model -replace '[\t|]', ' '); $num = $disco.Index }; $rotulo = ''; if ($ld.VolumeName) { $rotulo = ($ld.VolumeName -replace '[\t|]', ' ') }; $fs = ''; if ($ld.FileSystem) { $fs = $ld.FileSystem }; '{0}|{1}|{2}|{3}|{4}|{5}|{6}|{7}' -f $ld.DeviceID, $rotulo, $fs, $ld.Size, $ld.FreeSpace, $num, $modelo, ($ld.DeviceID -eq $sys) }"#;
    let saida = pwsh(script)?;
    Ok(parse_volumes(&saida))
}

fn firmware() -> &'static str {
    match pwsh("$env:firmware_type") {
        Ok(texto) if texto.to_ascii_lowercase().contains("uefi") => "winload.efi",
        _ => "winload.exe",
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

fn letra_por_rotulo(rotulo: &str) -> Resultado<String> {
    let script = format!(
        "(Get-Volume | Where-Object {{ $_.FileSystemLabel -eq '{}' }} | Select-Object -First 1 -ExpandProperty DriveLetter)",
        rotulo
    );
    let texto = pwsh(&script)?;
    let letra = texto.trim().chars().next().ok_or("unidade não encontrada")?;
    Ok(format!("{}:", letra.to_ascii_uppercase()))
}

fn informacoes_imagem(caminho: &Path) -> (String, String) {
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
    let mut versao = String::new();
    let mut arquitetura = String::new();
    for linha in texto.lines() {
        let linha = linha.trim();
        if linha.starts_with("Version:") {
            versao = linha.trim_start_matches("Version:").trim().to_string();
        }
        if linha.starts_with("Architecture:") {
            arquitetura = linha.trim_start_matches("Architecture:").trim().to_string();
        }
    }
    (versao, arquitetura)
}

/// O Windows Setup só lê `Autounattend.xml` na raiz da mídia. Grava com esse
/// nome tanto o XML gerado quanto o escolhido na interface.
const AUTOUNATTEND: &str = "Autounattend.xml";

/// Grava o XML do usuário por último: a ISO já foi extraída e nada mais o sobrescreve.
fn copiar_unattend(letra: &str, origem: Option<&str>) -> Resultado<()> {
    if let Some(caminho) = origem {
        let destino = format!("{}\\{}", letra, AUTOUNATTEND);
        fs::copy(caminho, &destino)
            .map_err(|erro| format!("unattend personalizado: {}", erro))?;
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
        &["/create".into(), "{ramdiskoptions}".into(), "/d".into(), nome.into()],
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
        &["/create".into(), "/d".into(), nome.into(), "/application".into(), "OSLOADER".into()],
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
            executar("bcdedit", &["/set".into(), identificador.clone(), chave.into(), valor])?;
        }
        executar("bcdedit", &["/displayorder".into(), identificador.clone(), "/addlast".into()])?;
        executar("bcdedit", &["/timeout".into(), "30".into()])?;
        Ok(())
    })();
    if let Err(erro) = resultado {
        // Não deixa entrada OSLOADER pela metade no BCD se algum /set falhar.
        let _ = executar("bcdedit", &["/delete".into(), identificador.clone(), "/f".into()]);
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

    diskpart(&format!(
        "select volume {}\nshrink desired={} minimum={}\ncreate partition primary\nformat quick fs=NTFS label=\"WinBoot\"\nassign\nexit\n",
        origem, desejado, minimo
    ))?;
    let letra = letra_por_rotulo("WinBoot")?;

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
        let (versao, arquitetura) = informacoes_imagem(caminho);
        gravar_unattend(&letra, &arquitetura)?;
        let _ = (versao, imagem_instalacao);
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
    let iso_montada = if origem.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("iso")) == Some(true) {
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

        let mut argumentos = vec![
            "/Apply-Image".to_string(),
            format!("/ImageFile:{}", arquivo),
        ];
        if swm {
            let entrada = Path::new(&arquivo);
            let padrao = format!(
                "{}\\{}*.swm",
                entrada.parent().unwrap_or(Path::new(".")).display(),
                entrada.file_stem().unwrap_or_default().to_string_lossy()
            );
            argumentos.push(format!("/SWMFile:{}", padrao));
        }
        argumentos.push("/Index:1".into());
        argumentos.push(format!("/ApplyDir:{}:\\", destino));
        executar("dism", &argumentos)?;
        copiar_unattend(&destino, unattend)?;

        let nome = informacoes_imagem(Path::new(&arquivo)).0;
        let titulo = if nome.is_empty() { "Windows" } else { nome.as_str() };
        let saida = executar(
            "bcdedit",
            &["-create".into(), "/d".into(), titulo.into(), "/application".into(), "OSLOADER".into()],
        )?;
        let identificador = guid(&saida)?;
        for (chave, valor) in [
            ("device", format!("partition={}", destino)),
            ("path", format!("\\Windows\\System32\\{}", firmware())),
            ("osdevice", format!("partition={}", destino)),
            ("systemroot", r"\Windows".into()),
        ] {
            executar("bcdedit", &["/set".into(), identificador.clone(), chave.into(), valor])?;
        }
        executar("bcdedit", &["/displayorder".into(), identificador.clone(), "/addlast".into()])?;
        executar("bcdedit", &["/timeout".into(), "30".into()])?;
        Ok(format!(
            "Windows aplicado em {}. Entrada BCD {} registrada.",
            destino, identificador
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

        executar("reg", &["delete".into(), r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\CompatMarkers".into(), "/f".into()]).ok();
        executar("reg", &["delete".into(), r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Shared".into(), "/f".into()]).ok();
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
                "SQ_SecureBootCapable=TRUE,SQ_SecureBootEnabled=TRUE,SQ_TpmVersion=2,SQ_RamMB=8192".into(),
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
    fn volumes_parseiam_saida_do_powershell() {
        let saida = concat!(
            "D:|WinBoot|NTFS|14415818752|5789462528|0|Samsung SSD 980 PRO|False\r\n",
            "C:|Windows|NTFS|511101108224|238000000000|0|Samsung SSD 980 PRO|True\r\n",
            "lixo sem separador\r\n",
        );
        let volumes = parse_volumes(saida);
        assert_eq!(volumes.len(), 2);
        // Ordenado por letra.
        assert_eq!(volumes[0].letra, "C:");
        assert!(volumes[0].sistema);
        assert_eq!(volumes[1].letra, "D:");
        assert_eq!(volumes[1].rotulo, "WinBoot");
        assert_eq!(volumes[1].disco_numero, Some(0));
        assert_eq!(volumes[1].disco_modelo, "Samsung SSD 980 PRO");
        assert!(!volumes[1].sistema);
        assert!(volumes[1].uso() > 0.0 && volumes[1].uso() < 1.0);
        assert!((volumes[1].total_gb() - 13.425).abs() < 0.01);
    }

    #[test]
    #[ignore]
    fn listar_volumes_real() {
        let volumes = listar_volumes().expect("consulta de volumes");
        assert!(!volumes.is_empty());
        for v in &volumes {
            println!(
                "{} rotulo={:?} fs={} disco={:?} modelo={:?} sistema={} {:.1} GB livres de {:.1} GB",
                v.letra, v.rotulo, v.sistema_arquivos, v.disco_numero, v.disco_modelo,
                v.sistema, v.livre_gb(), v.total_gb()
            );
        }
    }
}
