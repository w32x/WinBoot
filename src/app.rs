// idioma: Rust 2021, arquivo: app.rs, alvo: Rust egui/eframe 0.36.2 / Windows 11 x64
//! Casca do WinBoot em egui: trilho rotulado, cartoes de vidro sobre o acrilico
//! escuro, formulario de particao/imagem e execucao nativa em thread propria.
//! As operacoes chamam acoes.rs (diskpart, DISM, 7-Zip, BCD) sem arquivo .cmd.

use std::path::Path;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use egui::{Color32, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

use crate::acoes;
use crate::backdrop;
use crate::componentes::{self, centro_visual, texto_truncado, tint, TipoBotao};
use crate::icones::{self, Glifo};
use crate::tema::{self, *};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Secao {
    Inicio,
    Criar,
    Dual,
    Atualizar,
}

impl Secao {
    fn todas() -> [Self; 4] {
        [Self::Inicio, Self::Criar, Self::Dual, Self::Atualizar]
    }

    fn label(self) -> &'static str {
        match self {
            Self::Inicio => "Visão geral",
            Self::Criar => "Criar unidade de boot",
            Self::Dual => "Dual-boot",
            Self::Atualizar => "Atualizar Windows",
        }
    }

    fn curto(self) -> &'static str {
        match self {
            Self::Inicio => "Visão geral",
            Self::Criar => "Criar unidade",
            Self::Dual => "Dual-boot",
            Self::Atualizar => "Atualizar",
        }
    }

    fn icone(self) -> Glifo {
        match self {
            Self::Inicio => Glifo::Inicio,
            Self::Criar => Glifo::Disco,
            Self::Dual => Glifo::Duplicar,
            Self::Atualizar => Glifo::Atualizar,
        }
    }

    fn resumo(self) -> &'static str {
        match self {
            Self::Inicio => "Três operações sobre o disco e o inicializador do sistema.",
            Self::Criar => "Reduz uma partição e prepara WinPE ou recuperação com boot por RAMDISK.",
            Self::Dual => "Aplica uma imagem do Windows em outra partição e registra o boot.",
            Self::Atualizar => "Roda o setup da ISO com os requisitos do Windows 11 contornados.",
        }
    }

    fn detalhes(self) -> &'static [&'static str] {
        match self {
            Self::Inicio => &[],
            Self::Criar => &[
                "Reduz, formata em NTFS e atribui letra via diskpart.",
                "Extrai a ISO e as ferramentas DISM com 7-Zip.",
                "Grava Autounattend.xml e registra a entrada RAMDISK no BCD.",
            ],
            Self::Dual => &[
                "Monta ISOs e localiza install.wim, install.esd ou install.swm.",
                "Aplica a edição 1 com DISM /Apply-Image.",
                "Cria a entrada OSLOADER com a letra da partição escolhida.",
            ],
            Self::Atualizar => &[
                "Monta a ISO e localiza setup.exe ou setupprep.exe.",
                "Ajusta EditionID, ProductName e HwReqChkVars.",
                "Desmonta a imagem e remove C:\\$WINDOWS.~BT ao terminar.",
            ],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modo {
    Recuperacao,
    Instalador,
}

impl Modo {
    fn curto(self) -> &'static str {
        match self {
            Self::Recuperacao => "RECUPERAÇÃO",
            Self::Instalador => "INSTALADOR",
        }
    }

    fn detalhe(self) -> &'static str {
        match self {
            Self::Recuperacao => "Reserva 28.896 MB a 33.024 MB para a imagem de recuperação.",
            Self::Instalador => "Dimensiona a partição como ISO + 6 GB a 8 GB.",
        }
    }

    fn codigo(self) -> &'static str {
        match self {
            Self::Recuperacao => "R",
            Self::Instalador => "I",
        }
    }
}

/// Resultado da ultima operacao (so aparece quando ha sucesso ou falha).
enum Aviso {
    Ok(String),
    Erro(String),
}

impl Aviso {
    fn texto(&self) -> &str {
        match self {
            Aviso::Ok(t) | Aviso::Erro(t) => t,
        }
    }

    fn cor(&self) -> Color32 {
        match self {
            Aviso::Ok(_) => ok(),
            Aviso::Erro(_) => magenta(),
        }
    }
}

enum Trabalho {
    Criar {
        modo: String,
        particao: String,
        imagem: String,
        unattend: Option<String>,
    },
    Dual {
        particao: String,
        imagem: String,
        unattend: Option<String>,
    },
    Atualizar {
        imagem: String,
    },
}

impl Trabalho {
    fn executar(self) -> Result<String, String> {
        match self {
            Trabalho::Criar {
                modo,
                particao,
                imagem,
                unattend,
            } => acoes::criar(&modo, &particao, &imagem, unattend.as_deref()),
            Trabalho::Dual {
                particao,
                imagem,
                unattend,
            } => acoes::instalar(&particao, &imagem, unattend.as_deref()),
            Trabalho::Atualizar { imagem } => acoes::atualizar(&imagem),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TipoCampo {
    Modo,
    Particao,
    Imagem,
    Unattend,
}

struct LinhaCampo {
    glifo: Glifo,
    rotulo: &'static str,
    valor: String,
    vazio: &'static str,
    dica: String,
    tipo: TipoCampo,
}

enum Acao {
    Modo(Modo),
    EscolherParticao,
    EscolherImagem,
    EscolherUnattend,
}

pub struct WinBootApp {
    secao: Secao,
    modo: Modo,
    particao: String,
    imagem: String,
    unattend: String,
    aviso: Option<Aviso>,
    trabalho: Option<Receiver<Result<String, String>>>,
}

impl WinBootApp {
    pub fn new() -> Self {
        Self {
            secao: Secao::Inicio,
            modo: Modo::Recuperacao,
            particao: String::new(),
            imagem: String::new(),
            unattend: String::new(),
            aviso: None,
            trabalho: None,
        }
    }

    fn unidade(caminho: &Path) -> String {
        let texto = caminho.to_string_lossy();
        let mut caracteres = texto.chars();
        match (caracteres.next(), caracteres.next()) {
            (Some(letra), Some(':')) if letra.is_ascii_alphabetic() => {
                format!("{}:", letra.to_ascii_uppercase())
            }
            _ => texto.trim_end_matches('\\').to_string(),
        }
    }

    fn nome_arquivo(caminho: &str) -> String {
        if caminho.is_empty() {
            return String::new();
        }
        Path::new(caminho)
            .file_name()
            .map(|nome| nome.to_string_lossy().to_string())
            .unwrap_or_else(|| caminho.to_string())
    }

    fn escolher_particao(&mut self) {
        if let Some(caminho) = rfd::FileDialog::new()
            .set_title("Selecione a partição")
            .pick_folder()
        {
            self.particao = Self::unidade(&caminho);
            self.aviso = None;
        }
    }

    fn escolher_imagem(&mut self) {
        if let Some(caminho) = rfd::FileDialog::new()
            .set_title("Selecione a imagem do Windows")
            .add_filter("Imagens", &["iso", "esd", "wim", "swm"])
            .pick_file()
        {
            self.imagem = caminho.to_string_lossy().to_string();
            self.aviso = None;
        }
    }

    fn escolher_unattend(&mut self) {
        if let Some(caminho) = rfd::FileDialog::new()
            .set_title("Selecione um unattend.xml personalizado")
            .add_filter("XML", &["xml"])
            .pick_file()
        {
            self.unattend = caminho.to_string_lossy().to_string();
            self.aviso = None;
        }
    }

    fn pronto(&self, secao: Secao) -> bool {
        match secao {
            Secao::Inicio => false,
            Secao::Criar | Secao::Dual => !self.particao.is_empty() && !self.imagem.is_empty(),
            Secao::Atualizar => !self.imagem.is_empty(),
        }
    }

    fn iniciar(&mut self, secao: Secao) {
        if self.trabalho.is_some() {
            return;
        }
        if !self.pronto(secao) {
            self.aviso = Some(Aviso::Erro("Selecione os caminhos antes de iniciar.".into()));
            return;
        }
        let unattend = if self.unattend.is_empty() {
            None
        } else {
            Some(self.unattend.clone())
        };
        let trabalho = match secao {
            Secao::Criar => Trabalho::Criar {
                modo: self.modo.codigo().into(),
                particao: self.particao.clone(),
                imagem: self.imagem.clone(),
                unattend,
            },
            Secao::Dual => Trabalho::Dual {
                particao: self.particao.clone(),
                imagem: self.imagem.clone(),
                unattend,
            },
            Secao::Atualizar => Trabalho::Atualizar {
                imagem: self.imagem.clone(),
            },
            Secao::Inicio => return,
        };
        let (tx, rx) = channel();
        thread::spawn(move || {
            let _ = tx.send(trabalho.executar());
        });
        self.trabalho = Some(rx);
        self.aviso = None;
    }

    fn tarefas(&mut self, ctx: &egui::Context) {
        let estado = match self.trabalho.as_ref() {
            None => return,
            Some(rx) => rx.try_recv(),
        };
        match estado {
            Ok(resultado) => {
                self.trabalho = None;
                self.aviso = Some(match resultado {
                    Ok(texto) => Aviso::Ok(texto),
                    Err(erro) => Aviso::Erro(format!("Falha: {erro}")),
                });
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
            Err(TryRecvError::Disconnected) => {
                self.trabalho = None;
                self.aviso = Some(Aviso::Erro(
                    "A operação terminou sem resposta do sistema.".into(),
                ));
            }
        }
    }

    fn linhas(&self, secao: Secao) -> Vec<LinhaCampo> {
        let mut linhas = Vec::new();
        if secao == Secao::Criar {
            linhas.push(LinhaCampo {
                glifo: Glifo::Relogio,
                rotulo: "MODO",
                valor: self.modo.detalhe().into(),
                vazio: "",
                dica: self.modo.detalhe().into(),
                tipo: TipoCampo::Modo,
            });
        }
        if secao == Secao::Criar || secao == Secao::Dual {
            linhas.push(LinhaCampo {
                glifo: Glifo::Pasta,
                rotulo: "DISCO / PARTIÇÃO",
                valor: self.particao.clone(),
                vazio: "—",
                dica: self.particao.clone(),
                tipo: TipoCampo::Particao,
            });
        }
        linhas.push(LinhaCampo {
            glifo: if secao == Secao::Atualizar {
                Glifo::Midia
            } else {
                Glifo::Documento
            },
            rotulo: if secao == Secao::Atualizar { "ISO" } else { "IMAGEM DO WINDOWS" },
            valor: Self::nome_arquivo(&self.imagem),
            vazio: "—",
            dica: self.imagem.clone(),
            tipo: TipoCampo::Imagem,
        });
        if secao == Secao::Criar || secao == Secao::Dual {
            linhas.push(LinhaCampo {
                glifo: Glifo::Documento,
                rotulo: "AUTOUNATTEND",
                valor: Self::nome_arquivo(&self.unattend),
                vazio: "Opcional",
                dica: self.unattend.clone(),
                tipo: TipoCampo::Unattend,
            });
        }
        linhas
    }

    // ---------------------------------------------------------------- trilho

    fn trilho(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let largura = ui.available_width();
        let painter = ui.painter().clone();
        ui.add_space(4.0);

        for (indice, secao) in Secao::todas().into_iter().enumerate() {
            if indice > 0 {
                ui.add_space(4.0);
            }
            let ativo = self.secao == secao;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(largura, 40.0), Sense::click());
            if ui.is_rect_visible(rect) {
                let sobre = resp.hovered();
                if ativo {
                    painter.rect_filled(rect, 10, pressionado());
                } else if sobre {
                    painter.rect_filled(rect, 10, tint(rotulo(), 0.09));
                }
                let barra = Rect::from_min_size(
                    egui::pos2(rect.left() + 10.0, rect.center().y - 9.0),
                    Vec2::new(3.0, 18.0),
                );
                painter.rect_filled(
                    barra,
                    0,
                    if ativo {
                        amarelo()
                    } else if sobre {
                        rotulo_secundario()
                    } else {
                        separador()
                    },
                );
                let cor = if ativo || sobre {
                    rotulo()
                } else {
                    rotulo_secundario()
                };
                let alvo = Rect::from_min_size(
                    egui::pos2(rect.left() + 22.0, rect.center().y - 8.0),
                    Vec2::splat(16.0),
                );
                icones::glifo(ui, alvo, secao.icone(), 16.0, cor);
                let g = texto_truncado(
                    &painter,
                    secao.curto(),
                    semibold(13.0),
                    cor,
                    rect.right() - 10.0 - (rect.left() + 46.0),
                );
                painter.galley(
                    egui::pos2(rect.left() + 46.0, rect.center().y - centro_visual(&g)),
                    g,
                    cor,
                );
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.secao = secao;
            }
        }

    }

    // ---------------------------------------------------------------- inicio

    fn pagina_inicio(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let area = ui.max_rect();
        let largura = area.width();
        let painter = ui.painter().clone();

        let g_sub = painter.layout_no_wrap(
            "Unidade de boot, dual-boot e atualização do Windows.".into(),
            regular(14.0),
            rotulo_secundario(),
        );
        painter.galley(area.left_top(), g_sub, rotulo_secundario());

        let gap = 14.0;
        let larg_card = ((largura - gap * 2.0) / 3.0).floor();
        let topo = area.top() + 36.0;
        let base_status = area.bottom() - 36.0;
        let alt_card = (base_status - 20.0 - topo).clamp(190.0, 252.0);

        let mut escolhida: Option<Secao> = None;
        for (indice, secao) in [Secao::Criar, Secao::Dual, Secao::Atualizar]
            .into_iter()
            .enumerate()
        {
            let x = area.left() + indice as f32 * (larg_card + gap);
            let rect = Rect::from_min_size(egui::pos2(x, topo), Vec2::new(larg_card, alt_card));
            let resp = ui.interact(rect, ui.id().with(("card", indice)), Sense::click());
            let sobre = resp.hovered();
            if ui.is_rect_visible(rect) {
                painter.rect_filled(rect, 14, if sobre { pressionado() } else { elevado() });
                painter.rect_stroke(
                    rect,
                    14,
                    Stroke::new(
                        1.0,
                        if sobre {
                            tint(amarelo(), 0.55)
                        } else {
                            separador()
                        },
                    ),
                    StrokeKind::Inside,
                );
                let caixa = Rect::from_min_size(
                    egui::pos2(rect.left() + 18.0, rect.top() + 18.0),
                    Vec2::splat(46.0),
                );
                painter.rect_filled(caixa, 13, tint(amarelo(), if sobre { 0.24 } else { 0.14 }));
                icones::glifo(ui, caixa, secao.icone(), 24.0, amarelo());

                let g = painter.layout_no_wrap(secao.label().to_owned(), semibold(16.0), rotulo());
                painter.galley(
                    egui::pos2(rect.left() + 18.0, rect.top() + 80.0),
                    g,
                    rotulo(),
                );
                let g = painter.layout(
                    secao.resumo().to_owned(),
                    regular(13.0),
                    rotulo_secundario(),
                    larg_card - 36.0,
                );
                painter.galley(
                    egui::pos2(rect.left() + 18.0, rect.top() + 108.0),
                    g,
                    rotulo_secundario(),
                );

                let y_rod = rect.bottom() - 34.0;
                let g = painter.layout_no_wrap("Abrir".into(), semibold(13.0), amarelo());
                let larg_texto = g.size().x;
                painter.galley(
                    egui::pos2(rect.left() + 18.0, y_rod - centro_visual(&g) + 8.0),
                    g,
                    amarelo(),
                );
                let alvo = Rect::from_min_size(
                    egui::pos2(rect.left() + 18.0 + larg_texto + 6.0, y_rod - 7.0 + 8.0),
                    Vec2::splat(14.0),
                );
                icones::glifo(ui, alvo, Glifo::Seta, 14.0, amarelo());
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                escolhida = Some(secao);
            }
        }
        if let Some(secao) = escolhida {
            self.secao = secao;
        }

        self.desenhar_status(ui, area, area.width());
    }

    // ---------------------------------------------------------------- operacao

    fn pagina_operacao(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let area = ui.max_rect();
        let largura = area.width();
        let executando = self.trabalho.is_some();
        let atual = self.secao;
        let painter = ui.painter().clone();

        // --- Topo: botao voltar (so o icone) + titulo da secao ---
        let lb = 30.0;
        let rect_voltar =
            Rect::from_min_size(egui::pos2(area.left(), area.top()), Vec2::new(lb, 30.0));
        let resp_voltar = componentes::botao_icone_em(
            ui,
            rect_voltar,
            ui.id().with("voltar"),
            Glifo::Voltar,
            TipoBotao::Secundario,
            !executando,
        )
        .on_hover_text("Voltar (Esc)");
        if ui.is_rect_visible(rect_voltar) {
            let g = texto_truncado(
                &painter,
                atual.label(),
                display(20.0),
                rotulo(),
                largura - lb - 14.0,
            );
            painter.galley(
                egui::pos2(
                    rect_voltar.right() + 14.0,
                    rect_voltar.center().y - centro_visual(&g),
                ),
                g,
                rotulo(),
            );
        }
        if resp_voltar.clicked() {
            self.secao = Secao::Inicio;
        }

        // --- Resumo da secao ---
        let mut y = area.top() + 30.0 + 10.0;
        if ui.is_rect_visible(area) {
            let g = painter.layout(atual.resumo().to_owned(), regular(13.0), rotulo_secundario(), largura);
            let altura_resumo = g.size().y;
            painter.galley(egui::pos2(area.left(), y), g, rotulo_secundario());
            y += altura_resumo + 14.0;
        }

        // --- Cartao de campos ---
        let linhas = self.linhas(atual);
        let altura_linha = 54.0;
        let altura_cartao = altura_linha * linhas.len() as f32;
        let rect_cartao =
            Rect::from_min_size(egui::pos2(area.left(), y), Vec2::new(largura, altura_cartao));
        painter.rect_filled(rect_cartao, 14, elevado());
        painter.rect_stroke(
            rect_cartao,
            14,
            Stroke::new(1.0, separador()),
            StrokeKind::Inside,
        );

        let mut acao: Option<Acao> = None;
        for (indice, linha) in linhas.iter().enumerate() {
            let rect_linha = Rect::from_min_size(
                egui::pos2(rect_cartao.left(), rect_cartao.top() + indice as f32 * altura_linha),
                Vec2::new(largura, altura_linha),
            );
            if ui.is_rect_visible(rect_linha) {
                if indice > 0 {
                    let sep = Rect::from_min_size(
                        egui::pos2(rect_linha.left() + 44.0, rect_linha.top()),
                        Vec2::new(largura - 44.0, 0.5),
                    );
                    painter.rect_filled(sep, 0, separador());
                }
                let alvo = Rect::from_min_size(
                    egui::pos2(rect_linha.left() + 16.0, rect_linha.center().y - 9.0),
                    Vec2::splat(18.0),
                );
                icones::glifo(ui, alvo, linha.glifo, 18.0, rotulo_terciario());
                let g = painter.layout_no_wrap(linha.rotulo.to_owned(), mono_bold(11.0), rotulo_terciario());
                painter.galley(
                    egui::pos2(
                        rect_linha.left() + 44.0,
                        rect_linha.center().y - centro_visual(&g),
                    ),
                    g,
                    rotulo_terciario(),
                );
            }

            let x_controle = rect_linha.left() + 44.0 + 160.0;
            let cy = rect_linha.center().y;
            match linha.tipo {
                TipoCampo::Modo => {
                    let lb_r = componentes::largura_botao_pequeno(ui, Modo::Recuperacao.curto());
                    let lb_i = componentes::largura_botao_pequeno(ui, Modo::Instalador.curto());
                    let rect_r = Rect::from_min_size(
                        egui::pos2(x_controle, cy - 15.0),
                        Vec2::new(lb_r, 30.0),
                    );
                    let rect_i = Rect::from_min_size(
                        egui::pos2(rect_r.right() + 8.0, cy - 15.0),
                        Vec2::new(lb_i, 30.0),
                    );
                    let r = componentes::botao_em(
                        ui,
                        rect_r,
                        ui.id().with(("modo", 0)),
                        Modo::Recuperacao.curto(),
                        if self.modo == Modo::Recuperacao {
                            TipoBotao::Primario
                        } else {
                            TipoBotao::Secundario
                        },
                        !executando,
                    );
                    if r.clicked() {
                        acao = Some(Acao::Modo(Modo::Recuperacao));
                    }
                    let r = componentes::botao_em(
                        ui,
                        rect_i,
                        ui.id().with(("modo", 1)),
                        Modo::Instalador.curto(),
                        if self.modo == Modo::Instalador {
                            TipoBotao::Primario
                        } else {
                            TipoBotao::Secundario
                        },
                        !executando,
                    );
                    if r.clicked() {
                        acao = Some(Acao::Modo(Modo::Instalador));
                    }
                    if ui.is_rect_visible(rect_linha) {
                        let x_valor = rect_i.right() + 16.0;
                        let g = texto_truncado(
                            &painter,
                            &linha.valor,
                            regular(13.0),
                            rotulo_secundario(),
                            rect_linha.right() - 16.0 - x_valor,
                        );
                        painter.galley(egui::pos2(x_valor, cy - centro_visual(&g)), g, rotulo_secundario());
                    }
                }
                _ => {
                    let lb_sel = componentes::largura_botao_pequeno(ui, "SELECIONAR");
                    let rect_sel = Rect::from_min_size(
                        egui::pos2(x_controle, cy - 15.0),
                        Vec2::new(lb_sel, 30.0),
                    );
                    let id = ui.id().with(("sel", indice));
                    if componentes::botao_em(
                        ui,
                        rect_sel,
                        id,
                        "SELECIONAR",
                        TipoBotao::Secundario,
                        !executando,
                    )
                    .clicked()
                    {
                        acao = Some(match linha.tipo {
                            TipoCampo::Particao => Acao::EscolherParticao,
                            TipoCampo::Imagem => Acao::EscolherImagem,
                            TipoCampo::Unattend => Acao::EscolherUnattend,
                            TipoCampo::Modo => unreachable!(),
                        });
                    }
                    if ui.is_rect_visible(rect_linha) {
                        let x_valor = rect_sel.right() + 14.0;
                        let vazio = linha.valor.is_empty();
                        let texto = if vazio { linha.vazio } else { &linha.valor };
                        let cor = if vazio { rotulo_terciario() } else { rotulo() };
                        let g = texto_truncado(
                            &painter,
                            texto,
                            mono(13.0),
                            cor,
                            rect_linha.right() - 16.0 - x_valor,
                        );
                        let largura_texto = g.size().x;
                        painter.galley(
                            egui::pos2(x_valor, cy - centro_visual(&g)),
                            g,
                            cor,
                        );
                        if !linha.dica.is_empty() {
                            let alvo = Rect::from_min_size(
                                egui::pos2(x_valor, cy - 12.0),
                                Vec2::new(largura_texto.max(8.0), 24.0),
                            );
                            ui.interact(alvo, ui.id().with(("valor", indice)), Sense::hover())
                                .on_hover_text(&linha.dica);
                        }
                    }
                }
            }
        }
        match acao {
            Some(Acao::Modo(modo)) => self.modo = modo,
            Some(Acao::EscolherParticao) => self.escolher_particao(),
            Some(Acao::EscolherImagem) => self.escolher_imagem(),
            Some(Acao::EscolherUnattend) => self.escolher_unattend(),
            None => {}
        }

        // --- Detalhes da operacao ---
        let mut y_det = rect_cartao.bottom() + 16.0;
        if ui.is_rect_visible(area) {
            for detalhe in atual.detalhes() {
                let g = painter.layout(
                    (*detalhe).to_owned(),
                    regular(13.0),
                    rotulo_secundario(),
                    largura,
                );
                let h = g.size().y;
                painter.galley(
                    egui::pos2(area.left(), y_det),
                    g,
                    rotulo_secundario(),
                );
                y_det += h + 6.0;
            }
        }

        // --- Rodape: status + acao principal ---
        let y_sep = area.bottom() - 60.0;
        painter.rect_filled(
            Rect::from_min_size(egui::pos2(area.left(), y_sep), Vec2::new(largura, 0.5)),
            0,
            separador(),
        );
        if executando {
            let tempo = ui.input(|i| i.time);
            let pista = Rect::from_min_size(
                egui::pos2(area.left(), y_sep + 4.0),
                Vec2::new(largura, 3.0),
            );
            painter.rect_filled(pista, 1.5, pressionado());
            let segmento = (largura * 0.28).max(24.0);
            let curso = (largura - segmento).max(0.0);
            let fase = ((tempo * 0.55) % 1.0) as f32;
            let barra = Rect::from_min_size(
                egui::pos2(pista.left() + curso * fase, pista.top()),
                Vec2::new(segmento, 3.0),
            );
            painter.rect_filled(barra, 1.5, amarelo());
        }

        let texto_botao = if executando {
            "EXECUTANDO..."
        } else {
            "INICIAR PROCESSO"
        };
        let g_botao = painter.layout_no_wrap(texto_botao.into(), semibold(14.0), sobre_acento());
        let largura_botao = (g_botao.size().x + 48.0).ceil();
        let rect_botao = Rect::from_min_size(
            egui::pos2(area.right() - largura_botao, area.bottom() - 46.0),
            Vec2::new(largura_botao, 44.0),
        );
        let habilitado = self.pronto(atual) && !executando;
        let resp_botao = componentes::botao_principal_em(
            ui,
            rect_botao,
            ui.id().with("executar"),
            texto_botao,
            habilitado,
        );
        if resp_botao.clicked() {
            self.iniciar(atual);
        }

        let largura_status = (rect_botao.left() - 18.0 - area.left()).max(1.0);
        self.desenhar_status(ui, area, largura_status);
    }

    fn desenhar_status(&self, ui: &mut Ui, area: Rect, largura_max: f32) {
        let Some(aviso) = &self.aviso else { return };
        let painter = ui.painter().clone();
        let texto = aviso.texto();
        let cor = aviso.cor();
        let y = area.bottom() - 22.0;
        if ui.is_rect_visible(area) {
            let bolinha =
                Rect::from_min_size(egui::pos2(area.left(), y + 6.0), Vec2::splat(7.0));
            painter.rect_filled(bolinha, 4, cor);
            let g = texto_truncado(&painter, texto, mono(12.0), cor, largura_max - 18.0);
            painter.galley(egui::pos2(area.left() + 16.0, y), g, cor);
        }
        let alvo = Rect::from_min_size(
            egui::pos2(area.left(), y - 2.0),
            Vec2::new(largura_max, 20.0),
        );
        ui.interact(alvo, ui.id().with("status"), Sense::hover())
            .on_hover_text(texto);
    }
}

impl eframe::App for WinBootApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if backdrop::active() {
            [0.0; 4]
        } else {
            tema::opaco().to_normalized_gamma_f32()
        }
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        backdrop::apply_frame(frame, true);
        self.tarefas(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && self.secao != Secao::Inicio
            && self.trabalho.is_none()
        {
            self.secao = Secao::Inicio;
        }
        let area = ui.max_rect();
        let largura_trilho = 184.0;
        let trilho_rect = Rect::from_min_size(area.min, Vec2::new(largura_trilho, area.height()));
        let conteudo = Rect::from_min_max(
            egui::pos2(area.left() + largura_trilho + 24.0, area.top() + 16.0),
            egui::pos2(area.right() - 24.0, area.bottom() - 16.0),
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(trilho_rect.shrink2(Vec2::new(16.0, 16.0))),
            |ui| self.trilho(ui),
        );
        ui.scope_builder(UiBuilder::new().max_rect(conteudo), |ui| match self.secao {
            Secao::Inicio => self.pagina_inicio(ui),
            _ => self.pagina_operacao(ui),
        });
    }
}
