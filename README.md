<p align="center">
  <img src="assets/winboot-256.png" width="112" alt="Ícone do WinBoot: disco rígido laranja em quadrado escuro">
</p>

<h1 align="center">WinBoot</h1>

<p align="center">
  Prepara unidade de boot ou de recuperação em WinPE, instala dual-boot e atualiza o Windows 11 a partir de uma ISO, chamando <code>diskpart</code>, <code>dism</code>, <code>7z</code> e <code>bcdedit</code> direto do binário.
</p>

<p align="center">
  <img alt="Rust 2021" src="https://img.shields.io/badge/Rust-2021-DEA584?style=flat-square&logo=rust&logoColor=white">
  <img alt="Windows 11 x64" src="https://img.shields.io/badge/Windows%2011-x64-0078D4?style=flat-square&logo=windows11&logoColor=white">
  <img alt="egui 0.36.2" src="https://img.shields.io/badge/egui-0.36.2-FF6B2B?style=flat-square">
  <img alt="Administrador" src="https://img.shields.io/badge/manifesto-requireAdministrator-B45309?style=flat-square">
  <a href="https://github.com/w32x"><img alt="GitHub w32x" src="https://img.shields.io/badge/GitHub-w32x-181717?style=flat-square&logo=github&logoColor=white"></a>
  <a href="https://github.com/w32x/WinBoot/stargazers"><img alt="Estrelas no GitHub" src="https://img.shields.io/github/stars/w32x/WinBoot?style=flat-square&label=estrelas&color=FF6B2B&logo=github&logoColor=white"></a>
</p>

## O que é

WinBoot faz três coisas no disco e no BCD: prepara uma unidade de boot (WinPE com o instalador) ou de recuperação (RAMDISK), instala o Windows em outra partição como dual-boot e roda o setup de uma ISO para atualizar a instalação atual. O backend chama `diskpart`, `dism`, `7z.exe` e `bcdedit` direto por `Command`, sem `.cmd` intermediário.

O manifesto do executável é `requireAdministrator`. Sem o UAC, `diskpart`, DISM e `bcdedit` não fazem nada, então a elevação é pedida já na abertura.

## Operações

| Operação | O que acontece |
| --- | --- |
| **Criar unidade de boot** | Reduz uma partição, formata em NTFS e atribui a letra com `diskpart`. No modo instalador, extrai a ISO e as ferramentas do DISM com 7-Zip e grava o `Autounattend.xml`; no modo recuperação, reserva de 28.896 MB a 33.024 MB para a imagem e registra a entrada RAMDISK no BCD. |
| **Dual-boot** | Monta a ISO pela API nativa do Windows (`virtdisk.dll`, sem PowerShell) e aplica a edição 1 da imagem (`install.wim`, `.esd` ou `.swm`) com `dism` em outra partição; registra a entrada no BCD com `bcdedit` (`displayorder`, timeout de 30 s). O volume do Windows em uso não pode ser escolhido como destino. |
| **Atualizar Windows** | Executa o setup da ISO escolhida com os requisitos do Windows 11 contornados: grava um `Autounattend.xml` próprio ou copia o informado. |

## Como usar

1. Abra o `WinBoot.exe` e aceite o UAC.
2. Tenha em mãos a ISO do Windows 11.
3. Escolha a operação, selecione a ISO e a partição no seletor de discos (volumes fixos detectados na hora, com rótulo, disco físico, sistema de arquivos, barra de uso e espaço livre) e execute. No Dual-boot o volume do Windows atual aparece bloqueado; para instalar em dual-boot com só um volume, crie antes uma partição livre no Gerenciamento de Disco. O resultado da operação aparece no rodapé do app.
4. **Dependências**: o app procura a pasta `deps` na pasta do executável e até seis níveis acima; se não achar, procura em `C:\Program Files\7-Zip`. Ela precisa conter:

   | Arquivo | Função |
   | --- | --- |
   | `7z.exe` / `7z.dll` | Extrai `dism.7z` e imagens compactadas |
   | `dism.7z` | Ferramentas de imagem usadas no modo de boot |

   Os SHA-256 estão em `deps/hashes.txt`. Ao distribuir o passo a passo, leve a pasta `deps` junto do executável.

## Como compilar

Pré-requisitos: Windows 11 x64, toolchain Rust com alvo MSVC e Visual Studio Build Tools com o workload C++.

```powershell
cargo build --release
```

O executável sai em `target\release\WinBoot.exe`. O `build.rs` embute o manifesto (DPI por monitor, `comctl32` v6, execução elevada) e o ícone `assets/winboot.ico`.

Para uma cópia de teste sem UAC (só para abrir a janela; os comandos de disco continuam exigindo administrador):

```powershell
$env:WINBOOT_TESTE_SEM_ADMIN = "1"
cargo build --release
Remove-Item Env:WINBOOT_TESTE_SEM_ADMIN
```

## Estrutura

```text
WinBoot/
├─ assets/
│  ├─ icons/            ícones das telas
│  ├─ winboot.ico       ícone do exe
│  └─ winboot-256.png       imagem deste README
├─ deps/                7z.exe, 7z.dll, dism.7z, hashes.txt
├─ src/
│  ├─ acoes.rs          backend: diskpart, DISM, 7-Zip, bcdedit
│  ├─ app.rs            telas e estado
│  ├─ backdrop.rs, componentes.rs, icones.rs, tema.rs   interface (egui)
│  ├─ lib.rs
│  └─ main.rs           ponto de entrada
├─ build.rs             manifesto e ícone do executável
└─ Cargo.toml
```

## English

WinBoot is a native Windows 11 tool in Rust and egui that creates WinPE boot or recovery drives, installs Windows 11 in dual-boot on another partition and runs the ISO setup to upgrade the current install, calling diskpart, DISM, 7-Zip and bcdedit directly from the binary. The manifest requires Administrator because those tools need UAC. See the Portuguese sections above for the full details.

<p align="center">Feito por <a href="https://github.com/w32x">@w32x</a> · outros apps: <a href="https://github.com/w32x/ThermalStrike">ThermalStrike</a> · <a href="https://github.com/w32x/ByteClean">ByteClean</a> · <a href="https://github.com/w32x/OptiScaler">OptiScaler</a> · <a href="https://github.com/w32x/WinBoot">WinBoot</a> · <a href="https://w32x.github.io/">site</a></p>

<p align="center">Se este app te poupou tempo, deixa uma estrela no repositório: <a href="https://github.com/w32x/WinBoot/stargazers">github.com/w32x/WinBoot</a>.</p>
