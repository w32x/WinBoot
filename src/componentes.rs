// idioma: Rust 2021, arquivo: componentes.rs, alvo: Windows 11 x64 / egui 0.36
//! Primitivos da casa: superficies preenchidas, raio uniforme de 8 px, acento
//! ambar na acao principal, controles sem contorno e glifos desenhados a mao.

use egui::{Color32, CursorIcon, FontId, Id, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::icones::{self, Glifo};
use crate::tema;

/// Aplica alfa a uma cor do sistema sem sair da paleta.
pub fn tint(cor: Color32, alfa: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        cor.r(),
        cor.g(),
        cor.b(),
        (alfa.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Interpolacao linear entre duas cores (preserva o alfa da primeira).
fn misturar(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), a.a())
}

/// Centro vertical do desenho real dos glifos dentro da galley. O layout do
/// egui reserva descendente e entrelinha abaixo do texto, entao `size().y / 2`
/// deixa o texto alguns pixels acima do centro do controle; a caixa justa do
/// mesh (`mesh_bounds`) e a altura que o olho enxerga.
pub fn centro_visual(galley: &egui::Galley) -> f32 {
    if galley.mesh_bounds.is_positive() {
        galley.mesh_bounds.center().y
    } else {
        galley.size().y / 2.0
    }
}

/// Posicao para centralizar o texto no rect, usando o centro visual.
pub fn pos_texto_centrado(rect: egui::Rect, galley: &egui::Galley) -> egui::Pos2 {
    egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - centro_visual(galley),
    )
}

/// Texto numa linha truncado com reticencias quando nao cabe na largura.
pub fn texto_truncado(
    painter: &egui::Painter,
    texto: &str,
    fonte: FontId,
    cor: Color32,
    largura_max: f32,
) -> std::sync::Arc<egui::Galley> {
    let largo = painter.layout_no_wrap(texto.to_owned(), fonte.clone(), cor);
    if largo.size().x <= largura_max || texto.is_empty() {
        return largo;
    }
    let mut corte: Vec<char> = texto.chars().collect();
    while !corte.is_empty() {
        corte.pop();
        let mut tentativa: String = corte.iter().collect();
        tentativa.push('…');
        let g = painter.layout_no_wrap(tentativa, fonte.clone(), cor);
        if g.size().x <= largura_max {
            return g;
        }
    }
    painter.layout_no_wrap("…".into(), fonte, cor)
}

/// Preenchimento do controle conforme o estado do ponteiro.
fn fill_estado(tipo: TipoBotao, fill: Color32, hover: bool, pressionado: bool) -> Color32 {
    if pressionado {
        match tipo {
            TipoBotao::Secundario => misturar(fill, tema::rotulo(), 0.22),
            _ => misturar(fill, Color32::BLACK, 0.16),
        }
    } else if hover {
        match tipo {
            TipoBotao::Secundario => misturar(fill, tema::rotulo(), 0.12),
            _ => misturar(fill, Color32::WHITE, 0.18),
        }
    } else {
        fill
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TipoBotao {
    Primario,
    Secundario,
    Destrutivo,
}

fn estilo_pill(tipo: TipoBotao, habilitado: bool) -> (Color32, Color32, Color32) {
    match tipo {
        TipoBotao::Primario => {
            let fill = if habilitado {
                tema::amarelo()
            } else {
                tint(tema::amarelo(), 0.35)
            };
            let text = if habilitado {
                tema::sobre_acento()
            } else {
                tema::rotulo_terciario()
            };
            (fill, fill, text)
        }
        TipoBotao::Secundario => {
            let fill = if habilitado {
                tema::pressionado()
            } else {
                tema::elevado()
            };
            let text = if habilitado {
                tema::rotulo()
            } else {
                tema::rotulo_terciario()
            };
            (fill, fill, text)
        }
        TipoBotao::Destrutivo => {
            let fill = if habilitado {
                tema::magenta()
            } else {
                tint(tema::magenta(), 0.35)
            };
            let text = if habilitado {
                tema::sobre_acento()
            } else {
                tema::rotulo_terciario()
            };
            (fill, fill, text)
        }
    }
}

fn pintar_botao(
    ui: &Ui,
    rect: egui::Rect,
    habilitado: bool,
    tipo: TipoBotao,
    raio: u8,
    galley: &std::sync::Arc<egui::Galley>,
    hover: bool,
    pressionado: bool,
) {
    let (fill, border, text) = estilo_pill(tipo, habilitado);
    if !ui.is_rect_visible(rect) {
        return;
    }
    let ativo = fill_estado(tipo, fill, hover, pressionado);
    let cor = if habilitado { ativo } else { fill };
    ui.painter().rect_filled(rect, raio, cor);
    ui.painter().rect_stroke(
        rect,
        raio,
        Stroke::new(1.0, if habilitado { cor } else { border }),
        StrokeKind::Inside,
    );
    let pos = pos_texto_centrado(rect, galley);
    ui.painter().galley(pos, galley.clone(), text);
}

/// Largura natural de um botao pequeno com o texto dado.
pub fn largura_botao_pequeno(ui: &Ui, texto: &str) -> f32 {
    let galley =
        ui.painter()
            .layout_no_wrap(texto.to_owned(), tema::semibold(12.0), tema::rotulo());
    (galley.size().x + 11.0 * 2.0).ceil()
}

/// Botao desenhado dentro de um rect ja reservado pela linha (linhas de campo).
pub fn botao_em(
    ui: &mut Ui,
    rect: egui::Rect,
    id: Id,
    texto: &str,
    tipo: TipoBotao,
    habilitado: bool,
) -> Response {
    let (_, _, text) = estilo_pill(tipo, habilitado);
    let galley = ui
        .painter()
        .layout_no_wrap(texto.to_owned(), tema::semibold(12.0), text);
    let sense = if habilitado {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    pintar_botao(
        ui,
        rect,
        habilitado,
        tipo,
        9,
        &galley,
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    if habilitado {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Botao quadrado so com o glifo (ex.: VOLTAR), desenhado num rect ja reservado.
pub fn botao_icone_em(
    ui: &mut Ui,
    rect: egui::Rect,
    id: Id,
    glifo: Glifo,
    tipo: TipoBotao,
    habilitado: bool,
) -> Response {
    let (fill, border, text) = estilo_pill(tipo, habilitado);
    let sense = if habilitado {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    if ui.is_rect_visible(rect) {
        let ativo = fill_estado(
            tipo,
            fill,
            response.hovered(),
            response.is_pointer_button_down_on(),
        );
        let cor = if habilitado { ativo } else { fill };
        ui.painter().rect_filled(rect, 9, cor);
        ui.painter().rect_stroke(
            rect,
            9,
            Stroke::new(1.0, if habilitado { cor } else { border }),
            StrokeKind::Inside,
        );
        let alvo = egui::Rect::from_center_size(rect.center(), Vec2::splat(16.0));
        icones::glifo(ui, alvo, glifo, 16.0, text);
    }
    if habilitado {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Botao principal do rodape (INICIAR PROCESSO): 44 pontos, ambar.
pub fn botao_principal_em(
    ui: &mut Ui,
    rect: egui::Rect,
    id: Id,
    texto: &str,
    habilitado: bool,
) -> Response {
    let cor_texto = if habilitado {
        tema::sobre_acento()
    } else {
        tema::rotulo_terciario()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(texto.to_owned(), tema::semibold(14.0), cor_texto);
    let sense = if habilitado {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    let fill = if habilitado {
        tema::amarelo()
    } else {
        tint(tema::amarelo(), 0.35)
    };
    if ui.is_rect_visible(rect) {
        let cor = fill_estado(
            TipoBotao::Primario,
            fill,
            response.hovered(),
            response.is_pointer_button_down_on(),
        );
        ui.painter().rect_filled(rect, 12, cor);
        ui.painter()
            .rect_stroke(rect, 12, Stroke::new(1.0, cor), StrokeKind::Inside);
        let pos = pos_texto_centrado(rect, &galley);
        ui.painter().galley(pos, galley, cor_texto);
    }
    if habilitado {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}
