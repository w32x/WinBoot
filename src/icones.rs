// idioma: Rust 2021, arquivo: icones.rs, alvo: Windows 11 x64 / egui 0.36
//! Icones do Lucide (v0.469.0, licenca ISC) em SVG embutido. Os arquivos em
//! `assets/icons/` sao os SVGs originais com `currentColor` trocado por
//! `#ffffff`; a cor vem do tint da textura no painter, entao o mesmo glifo
//! serve para qualquer estado. Cada tamanho pedido e rasterizado pelo resvg
//! (via egui_extras) na resolucao fisica exata e fica em cache por sessao.

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Color32, Context, Rect, SizeHint, TextureHandle, TextureOptions, Ui, Vec2};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Glifo {
    Inicio,
    Disco,
    Duplicar,
    Atualizar,
    Voltar,
    Seta,
    Pasta,
    Documento,
    Midia,
    Check,
    Relogio,
}

impl Glifo {
    /// SVG Lucide correspondente, correto para `viewBox="0 0 24 24"`.
    fn svg(self) -> &'static str {
        match self {
            Self::Inicio => include_str!("../assets/icons/inicio.svg"),
            Self::Disco => include_str!("../assets/icons/disco.svg"),
            Self::Duplicar => include_str!("../assets/icons/duplicar.svg"),
            Self::Atualizar => include_str!("../assets/icons/atualizar.svg"),
            Self::Voltar => include_str!("../assets/icons/voltar.svg"),
            Self::Seta => include_str!("../assets/icons/seta.svg"),
            Self::Pasta => include_str!("../assets/icons/pasta.svg"),
            Self::Documento => include_str!("../assets/icons/documento.svg"),
            Self::Midia => include_str!("../assets/icons/midia.svg"),
            Self::Check => include_str!("../assets/icons/check.svg"),
            Self::Relogio => include_str!("../assets/icons/relogio.svg"),
        }
    }

    fn nome(self) -> &'static str {
        match self {
            Self::Inicio => "inicio",
            Self::Disco => "disco",
            Self::Duplicar => "duplicar",
            Self::Atualizar => "atualizar",
            Self::Voltar => "voltar",
            Self::Seta => "seta",
            Self::Pasta => "pasta",
            Self::Documento => "documento",
            Self::Midia => "midia",
            Self::Check => "check",
            Self::Relogio => "relogio",
        }
    }
}

thread_local! {
    /// Texturas brancas por (glifo, lado em pixels fisicos). Vivem enquanto o
    /// contexto do egui viver; o pintor so tinge na hora de desenhar.
    static TEXTURAS: RefCell<HashMap<(Glifo, u32), TextureHandle>> =
        RefCell::new(HashMap::new());
}

fn textura(ctx: &Context, tipo: Glifo, px: u32) -> Option<TextureHandle> {
    if let Some(handle) = TEXTURAS.with(|cache| cache.borrow().get(&(tipo, px)).cloned()) {
        return Some(handle);
    }
    let svg = tipo.svg().as_bytes();
    let imagem = egui_extras::image::load_svg_bytes_with_size(
        svg,
        SizeHint::Size {
            width: px,
            height: px,
            maintain_aspect_ratio: true,
        },
        &Default::default(),
    )
    .ok()?;
    let handle = ctx.load_texture(
        format!("icone-{}-{}", tipo.nome(), px),
        imagem,
        TextureOptions::LINEAR,
    );
    TEXTURAS.with(|cache| cache.borrow_mut().insert((tipo, px), handle.clone()));
    Some(handle)
}

/// Desenha o glifo centrado em `alvo`, com o lado dado por `tamanho` e a cor
/// `cor` (alpha incluso) aplicada como tint sobre o traco branco.
pub fn glifo(ui: &Ui, alvo: Rect, tipo: Glifo, tamanho: f32, cor: Color32) {
    let ppp = ui.ctx().pixels_per_point();
    // Resolucao fisica exata, arredondada para cima em multiplos de 8 e
    // limitada a 16..=128 px: poucas texturas por glifo e traco nitido em
    // qualquer DPI.
    let lado = ((tamanho * ppp).ceil().max(1.0) as u32).clamp(16, 128);
    let px = lado.div_ceil(8) * 8;
    let Some(tex) = textura(ui.ctx(), tipo, px) else {
        return;
    };
    let rect = Rect::from_center_size(alvo.center(), Vec2::splat(tamanho));
    ui.painter().image(
        tex.id(),
        rect,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        cor,
    );
}
