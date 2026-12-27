// idioma: Rust 2021, arquivo: tema.rs, alvo: Windows 11 x64 / egui 0.36
//! Tokens no estilo da casa (familia VODKA): carvao vulcanico, um acento
//! ambar, superficies preenchidas e veu translucido sobre o acrilico escuro.

use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, FontTweak};

/// Fundo do cliente: transparente para o acrilico escuro aparecer.
pub fn fundo() -> Color32 {
    Color32::TRANSPARENT
}

/// Cor solida da janela quando o material nao esta ativo.
pub fn opaco() -> Color32 {
    Color32::from_rgb(0x0C, 0x0B, 0x0A)
}

/// Moldura e trilho lateral: carvao vulcanico (#0c0b0a) com veu.
pub fn superficie() -> Color32 {
    Color32::from_rgba_unmultiplied(0x0C, 0x0B, 0x0A, 0xD9)
}

/// Cartoes e linhas elevadas.
pub fn elevado() -> Color32 {
    Color32::from_rgba_unmultiplied(0x17, 0x15, 0x13, 0xE6)
}

/// Superficie preenchida de controles (botoes, linhas, selecao).
pub fn pressionado() -> Color32 {
    Color32::from_rgb(0x24, 0x20, 0x1D)
}

pub fn rotulo() -> Color32 {
    Color32::from_rgb(0xF2, 0xED, 0xE9)
}

pub fn rotulo_secundario() -> Color32 {
    Color32::from_rgb(0xA6, 0x9B, 0x93)
}

pub fn rotulo_terciario() -> Color32 {
    Color32::from_rgb(0x76, 0x6C, 0x65)
}

pub fn separador() -> Color32 {
    Color32::from_rgb(0x33, 0x2E, 0x2A)
}

pub fn borda() -> Color32 {
    Color32::from_rgb(0x33, 0x2E, 0x2A)
}

/// Acento ambar / ember: acao principal e icones da operacao.
pub fn amarelo() -> Color32 {
    Color32::from_rgb(0xFF, 0x6B, 0x2B)
}

pub fn laranja() -> Color32 {
    Color32::from_rgb(0xFF, 0xB8, 0x4A)
}

pub fn magenta() -> Color32 {
    Color32::from_rgb(0xFF, 0x3B, 0x5C)
}

pub fn vermelho() -> Color32 {
    magenta()
}

pub fn ok() -> Color32 {
    Color32::from_rgb(0x7B, 0xD8, 0x8F)
}

/// Escuro do texto sobre o acento.
pub fn sobre_acento() -> Color32 {
    Color32::from_rgb(0x0C, 0x0B, 0x0A)
}

// ---------------------------------------------------------------- tipografia

/// As familias vem de Bahnschrift (variavel, eixo `wght`) e Consolas; se o
/// arquivo faltar, caem na face embutida do egui.
pub fn instalar(ctx: &egui::Context) {
    let ler = |arquivo: &str| std::fs::read(format!(r"C:\Windows\Fonts\{arquivo}")).ok();
    let mut fonts = FontDefinitions::default();

    let bahn = ler("bahnschrift.ttf").or_else(|| ler("segoeui.ttf"));
    let mono = ler("consola.ttf").or_else(|| ler("segoeui.ttf"));
    let mono_bold = ler("consolab.ttf")
        .or_else(|| ler("consolab.ttf"))
        .or_else(|| mono.clone());

    match bahn {
        Some(bytes) => {
            for (chave, peso) in [("wb-400", 400.0f32), ("wb-600", 600.0), ("wb-700", 700.0)] {
                let data = FontData::from_owned(bytes.clone()).tweak(FontTweak {
                    coords: VariationCoords::new([("wght", peso)]),
                    ..Default::default()
                });
                fonts.font_data.insert(chave.to_owned(), Arc::new(data));
                fonts
                    .families
                    .insert(FontFamily::Name(chave.into()), vec![chave.to_owned()]);
            }
            if let Some(default) = fonts.families.get_mut(&FontFamily::Proportional) {
                default.insert(0, "wb-400".to_owned());
            }
        }
        None => {
            for chave in ["wb-400", "wb-600", "wb-700"] {
                fonts.families.insert(
                    FontFamily::Name(chave.into()),
                    vec!["Ubuntu-Light".to_owned()],
                );
            }
        }
    }

    let mut mono_ok = true;
    match mono {
        Some(bytes) => {
            fonts
                .font_data
                .insert("wb-mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.insert(
                FontFamily::Name("wb-mono".into()),
                vec!["wb-mono".to_owned()],
            );
        }
        None => mono_ok = false,
    }
    match mono_bold {
        Some(bytes) if mono_ok => {
            fonts.font_data.insert(
                "wb-mono-bold".to_owned(),
                Arc::new(FontData::from_owned(bytes)),
            );
            fonts.families.insert(
                FontFamily::Name("wb-mono-bold".into()),
                vec!["wb-mono-bold".to_owned()],
            );
        }
        _ => {
            fonts.families.insert(
                FontFamily::Name("wb-mono-bold".into()),
                vec!["Ubuntu-Light".to_owned()],
            );
            if !mono_ok {
                fonts.families.insert(
                    FontFamily::Name("wb-mono".into()),
                    vec!["Ubuntu-Light".to_owned()],
                );
            }
        }
    }

    ctx.set_fonts(fonts);

    // O estilo global nao pinta paineis opacos: a superficie e transparente.
    let mut style = (*ctx.global_style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.panel_fill = Color32::TRANSPARENT;
    style.visuals.window_fill = elevado();
    style.visuals.override_text_color = Some(rotulo());
    style.interaction.selectable_labels = false;
    ctx.set_global_style(style);
    ctx.options_mut(|options| options.reduce_texture_memory = true);
}

pub fn regular(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-400".into()))
}

pub fn semibold(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-600".into()))
}

pub fn bold(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-700".into()))
}

/// A face de Display: titulos de janela, numeros grandes e a acao principal.
pub fn display(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-700".into()))
}

pub fn mono(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-mono".into()))
}

pub fn mono_bold(tamanho: f32) -> FontId {
    FontId::new(tamanho, FontFamily::Name("wb-mono-bold".into()))
}
