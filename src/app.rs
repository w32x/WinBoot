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
            Self::Criar => {
                "Reduz uma partição e prepara WinPE ou recuperação com boot por RAMDISK."
            }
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

#[derive(Default)]
struct EstadoSeletor {
    aberto: bool,
    rolagem: f32,
}

pub struct WinBootApp {
    secao: Secao,
    modo: Modo,
    particao: String,
    imagem: String,
    unattend: String,
    aviso: Option<Aviso>,
    trabalho: Option<Receiver<Result<String, String>>>,
    seletor: EstadoSeletor,
    discos: Option<Vec<acoes::Volume>>,
    discos_erro: Option<String>,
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
            seletor: EstadoSeletor::default(),
            discos: None,
            discos_erro: None,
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

    /// Relê os volumes fixos pela API do Windows (instantâneo, sem processo
    /// externo): letra, rótulo, file system, disco físico e espaço livre.
    fn recarregar_discos(&mut self) {
        match acoes::listar_volumes() {
            Ok(volumes) => {
                self.discos = Some(volumes);
                self.discos_erro = None;
            }
            Err(erro) => {
                self.discos = None;
                self.discos_erro = Some(erro);
            }
        }
    }

    fn carregar_discos(&mut self) {
        if self.discos.is_none() && self.discos_erro.is_none() {
            self.recarregar_discos();
        }
    }

    fn abrir_seletor_discos(&mut self) {
        self.seletor.aberto = true;
        self.seletor.rolagem = 0.0;
        self.aviso = None;
        self.recarregar_discos();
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

    /// Troca de seção; ao entrar no Dual-boot, um destino que seja o volume do
    /// Windows atual é descartado para obrigar a escolher outra partição.
    fn definir_secao(&mut self, secao: Secao) {
        if secao == Secao::Dual
            && !self.particao.is_empty()
            && acoes::validar_destino_dual(&self.particao).is_err()
        {
            self.particao.clear();
        }
        self.secao = secao;
    }

    fn iniciar(&mut self, secao: Secao) {
        if self.trabalho.is_some() {
            return;
        }
        if secao == Secao::Dual && !self.particao.is_empty() {
            if let Err(erro) = acoes::validar_destino_dual(&self.particao) {
                self.aviso = Some(Aviso::Erro(format!("Falha: {erro}")));
                return;
            }
        }
        if !self.pronto(secao) {
            self.aviso = Some(Aviso::Erro(
                "Selecione os caminhos antes de iniciar.".into(),
            ));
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

    fn linha_particao(&self) -> LinhaCampo {
        let volume = self
            .discos
            .as_ref()
            .and_then(|volumes| volumes.iter().find(|vol| vol.letra == self.particao));
        let (valor, dica) = match volume {
            Some(vol) => {
                let rotulo = if vol.rotulo.is_empty() {
                    "Sem rótulo".to_string()
                } else {
                    vol.rotulo.clone()
                };
                let valor = format!("{}  {}  {}", vol.letra, rotulo, gb_curto(vol.total_bytes));
                let mut partes = vec![format!("{} · {}", vol.letra, rotulo)];
                if !vol.sistema_arquivos.is_empty() {
                    partes.push(vol.sistema_arquivos.clone());
                }
                if let Some(numero) = vol.disco_numero {
                    let modelo = if vol.disco_modelo.is_empty() {
                        format!("Disco {}", numero)
                    } else {
                        format!("Disco {} · {}", numero, vol.disco_modelo)
                    };
                    partes.push(modelo);
                }
                partes.push(format!(
                    "{} livres de {}",
                    gb_curto(vol.livre_bytes),
                    gb_curto(vol.total_bytes)
                ));
                (valor, partes.join(" · "))
            }
            None => (self.particao.clone(), self.particao.clone()),
        };
        LinhaCampo {
            glifo: Glifo::Disco,
            rotulo: "DISCO / PARTIÇÃO",
            valor,
            vazio: "—",
            dica,
            tipo: TipoCampo::Particao,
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
            linhas.push(self.linha_particao());
        }
        linhas.push(LinhaCampo {
            glifo: if secao == Secao::Atualizar {
                Glifo::Midia
            } else {
                Glifo::Documento
            },
            rotulo: if secao == Secao::Atualizar {
                "ISO"
            } else {
                "IMAGEM DO WINDOWS"
            },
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
                self.definir_secao(secao);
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
            self.definir_secao(secao);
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
            let g = painter.layout(
                atual.resumo().to_owned(),
                regular(13.0),
                rotulo_secundario(),
                largura,
            );
            let altura_resumo = g.size().y;
            painter.galley(egui::pos2(area.left(), y), g, rotulo_secundario());
            y += altura_resumo + 14.0;
        }

        // --- Cartao de campos ---
        let linhas = self.linhas(atual);
        let altura_linha = 54.0;
        let altura_cartao = altura_linha * linhas.len() as f32;
        let rect_cartao = Rect::from_min_size(
            egui::pos2(area.left(), y),
            Vec2::new(largura, altura_cartao),
        );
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
                egui::pos2(
                    rect_cartao.left(),
                    rect_cartao.top() + indice as f32 * altura_linha,
                ),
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
                let g = painter.layout_no_wrap(
                    linha.rotulo.to_owned(),
                    mono_bold(11.0),
                    rotulo_terciario(),
                );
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
                        painter.galley(
                            egui::pos2(x_valor, cy - centro_visual(&g)),
                            g,
                            rotulo_secundario(),
                        );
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
                        painter.galley(egui::pos2(x_valor, cy - centro_visual(&g)), g, cor);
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
            Some(Acao::EscolherParticao) => self.abrir_seletor_discos(),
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
                painter.galley(egui::pos2(area.left(), y_det), g, rotulo_secundario());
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

    // ---------------------------------------------------------------- seletor de discos

    fn desenhar_seletor(&mut self, ctx: &egui::Context) {
        if !self.seletor.aberto {
            return;
        }
        let tela = ctx.content_rect();
        let volumes = self.discos.clone();
        let erro = self.discos_erro.clone();
        let atual = self.particao.clone();
        let dual = self.secao == Secao::Dual;
        let mut rolagem = self.seletor.rolagem;
        let mut fechar = false;
        let mut escolha: Option<String> = None;
        let mut atualizar = false;

        const PAD: f32 = 22.0;
        const ALT_ITEM: f32 = 64.0;
        const GAP_ITEM: f32 = 6.0;
        const ALT_RODAPE: f32 = 32.0;

        let largura = 580.0_f32.min((tela.width() - 48.0).max(320.0));
        let largura_interna = largura - PAD * 2.0;
        let painter_medida = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("winboot-seletor-medida"),
        ));
        let g_titulo =
            painter_medida.layout_no_wrap("Selecionar disco".into(), display(19.0), rotulo());
        let subtitulo = if dual {
            "Volumes fixos detectados neste computador. O volume do Windows atual não pode ser destino do dual-boot."
        } else {
            "Volumes fixos detectados neste computador. Escolha a partição usada na operação."
        };
        let g_sub = painter_medida.layout(
            subtitulo.into(),
            regular(12.5),
            rotulo_secundario(),
            largura_interna,
        );

        // A lista rola dentro da própria área quando os volumes não cabem na janela.
        let n_volumes = volumes.as_ref().map(|v| v.len()).unwrap_or(0);
        let conteudo_lista = if n_volumes > 0 {
            n_volumes as f32 * ALT_ITEM + (n_volumes - 1) as f32 * GAP_ITEM
        } else {
            0.0
        };
        let altura_lista_max = (tela.height() - 236.0).max(ALT_ITEM);
        let altura_lista = if n_volumes > 0 {
            conteudo_lista.min(altura_lista_max)
        } else {
            38.0
        };
        let altura = PAD
            + g_titulo.size().y
            + 4.0
            + g_sub.size().y
            + 12.0
            + altura_lista
            + 12.0
            + ALT_RODAPE
            + PAD;
        let x_min = tela.left() + 8.0;
        let x_max = (tela.right() - largura - 8.0).max(x_min);
        let y_min = tela.top() + 8.0;
        let y_max = (tela.bottom() - altura - 8.0).max(y_min);
        let pos = egui::pos2(
            (tela.center().x - largura / 2.0).clamp(x_min, x_max),
            (tela.center().y - altura / 2.0).clamp(y_min, y_max),
        );

        // Véu: escurece o fundo e absorve o clique fora do painel.
        egui::Area::new(egui::Id::new("winboot-seletor-veu"))
            .order(egui::Order::Foreground)
            .fixed_pos(tela.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(tela.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, 0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
                if resp.clicked() {
                    fechar = true;
                }
            });

        egui::Area::new(egui::Id::new("winboot-seletor"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(largura, altura), Sense::hover());
                // Registrado antes dos itens: absorve cliques no painel sem vazar para o véu.
                ui.interact(rect, ui.id().with("painel-fundo"), Sense::click());
                let painter = ui.painter().clone();
                painter.rect_filled(rect, 16, Color32::from_rgb(0x17, 0x15, 0x13));
                painter.rect_stroke(rect, 16, Stroke::new(1.0, separador()), StrokeKind::Inside);

                let left = rect.left() + PAD;
                let mut y = rect.top() + PAD;
                painter.galley(egui::pos2(left, y), g_titulo.clone(), rotulo());
                y += g_titulo.size().y + 4.0;
                painter.galley(egui::pos2(left, y), g_sub.clone(), rotulo_secundario());
                y += g_sub.size().y + 12.0;

                let rect_lista = Rect::from_min_size(
                    egui::pos2(left, y),
                    Vec2::new(largura_interna, altura_lista),
                );

                match &volumes {
                    Some(vols) if !vols.is_empty() => {
                        let rolagem_max = (conteudo_lista - altura_lista).max(0.0);
                        let sobre_lista = ctx
                            .input(|i| i.pointer.hover_pos())
                            .map(|p| rect_lista.contains(p))
                            .unwrap_or(false);
                        if sobre_lista && rolagem_max > 0.0 {
                            let delta = ctx.input(|i| i.smooth_scroll_delta.y);
                            if delta.abs() > 0.25 {
                                rolagem = (rolagem - delta).clamp(0.0, rolagem_max);
                            }
                        }
                        let painter_lista = ui.painter().with_clip_rect(rect_lista);
                        let mut y_item = rect_lista.top() - rolagem;
                        for (indice, vol) in vols.iter().enumerate() {
                            let rect_item = Rect::from_min_size(
                                egui::pos2(left, y_item),
                                Vec2::new(largura_interna, ALT_ITEM),
                            );
                            if rect_item.bottom() > rect_lista.top()
                                && rect_item.top() < rect_lista.bottom()
                            {
                                let id_item = ui.id().with(("disco-item", indice));
                                let bloqueado = dual && vol.sistema;
                                let resp = ui
                                    .interact(
                                        rect_item.intersect(rect_lista),
                                        id_item,
                                        if bloqueado {
                                            Sense::hover()
                                        } else {
                                            Sense::click()
                                        },
                                    );
                                let resp = if bloqueado {
                                    resp.on_hover_text(
                                        "O volume do Windows atual não pode ser destino do dual-boot.",
                                    )
                                } else {
                                    resp.on_hover_cursor(CursorIcon::PointingHand)
                                };
                                let selecionado = atual == vol.letra;
                                let sobre = resp.hovered() && !bloqueado;
                                if ui.is_rect_visible(rect_item) {
                                    let marcado = selecionado && !bloqueado;
                                    let fundo = if marcado {
                                        tint(amarelo(), 0.10)
                                    } else if sobre {
                                        pressionado()
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    painter_lista.rect_filled(rect_item, 10, fundo);
                                    painter_lista.rect_stroke(
                                        rect_item,
                                        10,
                                        Stroke::new(
                                            1.0,
                                            if marcado {
                                                tint(amarelo(), 0.65)
                                            } else if sobre {
                                                separador()
                                            } else {
                                                tint(separador(), 0.55)
                                            },
                                        ),
                                        StrokeKind::Inside,
                                    );

                                    let cor_letra = if bloqueado {
                                        rotulo_terciario()
                                    } else if selecionado {
                                        amarelo()
                                    } else {
                                        rotulo()
                                    };
                                    let g_letra = painter_lista.layout_no_wrap(
                                        vol.letra.clone(),
                                        display(22.0),
                                        cor_letra,
                                    );
                                    painter_lista.galley(
                                        egui::pos2(
                                            rect_item.left() + 14.0,
                                            rect_item.center().y - centro_visual(&g_letra),
                                        ),
                                        g_letra,
                                        cor_letra,
                                    );

                                    let x = rect_item.left() + 72.0;
                                    let direita = rect_item.right() - 14.0;

                                    let nome = if vol.rotulo.is_empty() {
                                        "Sem rótulo".to_string()
                                    } else {
                                        vol.rotulo.clone()
                                    };
                                    let cor_nome = if bloqueado || vol.rotulo.is_empty() {
                                        rotulo_secundario()
                                    } else {
                                        rotulo()
                                    };
                                    let g_nome = texto_truncado(
                                        &painter_lista,
                                        &nome,
                                        semibold(14.0),
                                        cor_nome,
                                        direita - x - if vol.sistema { 104.0 } else { 30.0 },
                                    );
                                    let y1 = rect_item.top() + 9.0;
                                    painter_lista.galley(
                                        egui::pos2(x, y1),
                                        g_nome.clone(),
                                        cor_nome,
                                    );
                                    if vol.sistema {
                                        let cor_selo = if bloqueado {
                                            rotulo_terciario()
                                        } else {
                                            amarelo()
                                        };
                                        let g_selo = painter_lista.layout_no_wrap(
                                            "SISTEMA".into(),
                                            mono_bold(9.5),
                                            cor_selo,
                                        );
                                        let px = x + g_nome.size().x + 10.0;
                                        let selo = Rect::from_min_size(
                                            egui::pos2(px, y1 + 3.0),
                                            Vec2::new(g_selo.size().x + 12.0, 15.0),
                                        );
                                        painter_lista.rect_filled(
                                            selo,
                                            5,
                                            if bloqueado {
                                                tint(separador(), 0.5)
                                            } else {
                                                tint(amarelo(), 0.16)
                                            },
                                        );
                                        painter_lista.galley(
                                            egui::pos2(
                                                selo.left() + 6.0,
                                                selo.center().y - centro_visual(&g_selo),
                                            ),
                                            g_selo,
                                            cor_selo,
                                        );
                                    }
                                    if marcado && rect_lista.contains_rect(rect_item) {
                                        let alvo = Rect::from_min_size(
                                            egui::pos2(direita - 16.0, y1 + 2.0),
                                            Vec2::splat(16.0),
                                        );
                                        icones::glifo(ui, alvo, Glifo::Check, 16.0, amarelo());
                                    }

                                    let mut origem: Vec<String> = Vec::new();
                                    if let Some(numero) = vol.disco_numero {
                                        origem.push(format!("Disco {}", numero));
                                    }
                                    if !vol.disco_modelo.is_empty() {
                                        origem.push(vol.disco_modelo.clone());
                                    }
                                    if !vol.sistema_arquivos.is_empty() {
                                        origem.push(vol.sistema_arquivos.clone());
                                    }
                                    let origem = origem.join(" · ");
                                    let g_origem = texto_truncado(
                                        &painter_lista,
                                        &origem,
                                        mono(11.0),
                                        rotulo_secundario(),
                                        direita - x,
                                    );
                                    let y2 = y1 + 22.0;
                                    painter_lista.galley(
                                        egui::pos2(x, y2),
                                        g_origem,
                                        rotulo_secundario(),
                                    );

                                    let y3 = y2 + 20.0;
                                    let g_livre = painter_lista.layout_no_wrap(
                                        format!(
                                            "{} livres de {}",
                                            gb_curto(vol.livre_bytes),
                                            gb_curto(vol.total_bytes)
                                        ),
                                        regular(11.5),
                                        rotulo_secundario(),
                                    );
                                    let larg_barra =
                                        (direita - x - g_livre.size().x - 12.0).max(60.0);
                                    let pista = Rect::from_min_size(
                                        egui::pos2(x, y3),
                                        Vec2::new(larg_barra, 5.0),
                                    );
                                    painter_lista.rect_filled(pista, 2.5, separador());
                                    let uso = vol.uso().clamp(0.0, 1.0);
                                    if uso > 0.0 {
                                        let barra = Rect::from_min_size(
                                            pista.min,
                                            Vec2::new((larg_barra * uso).max(2.0), 5.0),
                                        );
                                        let cor_barra = if uso >= 0.90 {
                                            magenta()
                                        } else if uso >= 0.75 {
                                            laranja()
                                        } else {
                                            amarelo()
                                        };
                                        painter_lista.rect_filled(barra, 2.5, cor_barra);
                                    }
                                    painter_lista.galley(
                                        egui::pos2(
                                            pista.right() + 12.0,
                                            pista.center().y - centro_visual(&g_livre),
                                        ),
                                        g_livre,
                                        rotulo_secundario(),
                                    );
                                }
                                if !bloqueado && resp.clicked() {
                                    escolha = Some(vol.letra.clone());
                                }
                            }
                            y_item += ALT_ITEM + GAP_ITEM;
                        }

                        // Barra de rolagem fina quando a lista não cabe.
                        if rolagem_max > 0.0 {
                            let trilho = Rect::from_min_size(
                                egui::pos2(rect_lista.right() - 4.0, rect_lista.top()),
                                Vec2::new(3.0, rect_lista.height()),
                            );
                            let polegar = (rect_lista.height() * altura_lista / conteudo_lista)
                                .clamp(24.0, rect_lista.height());
                            let curso = rect_lista.height() - polegar;
                            let topo =
                                rect_lista.top() + curso * (rolagem / rolagem_max).clamp(0.0, 1.0);
                            painter_lista.rect_filled(trilho, 1.5, tint(separador(), 0.5));
                            painter_lista.rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(trilho.left(), topo),
                                    Vec2::new(3.0, polegar),
                                ),
                                1.5,
                                rotulo_terciario(),
                            );
                        }
                    }
                    _ => {
                        let (texto, cor) = match (&volumes, &erro) {
                            (_, Some(msg)) => (
                                format!("Não foi possível listar os discos: {}", msg.trim()),
                                magenta(),
                            ),
                            (Some(_), None) => (
                                "Nenhum volume fixo com letra encontrado.".to_string(),
                                rotulo_secundario(),
                            ),
                            (None, None) => (
                                "Nenhum volume fixo com letra encontrado.".to_string(),
                                rotulo_secundario(),
                            ),
                        };
                        let g = painter_medida.layout(texto, regular(12.5), cor, largura_interna);
                        painter.galley(egui::pos2(left, rect_lista.top() + 4.0), g, cor);
                    }
                }

                // Rodapé: ações à direita, dica à esquerda.
                let y_rod = rect.bottom() - PAD - ALT_RODAPE;
                let lb_fechar = componentes::largura_botao_pequeno(ui, "FECHAR");
                let rect_fechar = Rect::from_min_size(
                    egui::pos2(rect.right() - PAD - lb_fechar, y_rod),
                    Vec2::new(lb_fechar, 30.0),
                );
                if componentes::botao_em(
                    ui,
                    rect_fechar,
                    ui.id().with("seletor-fechar"),
                    "FECHAR",
                    TipoBotao::Secundario,
                    true,
                )
                .clicked()
                {
                    fechar = true;
                }
                let lb_atualizar = componentes::largura_botao_pequeno(ui, "ATUALIZAR");
                let rect_atualizar = Rect::from_min_size(
                    egui::pos2(rect_fechar.left() - 8.0 - lb_atualizar, y_rod),
                    Vec2::new(lb_atualizar, 30.0),
                );
                if componentes::botao_em(
                    ui,
                    rect_atualizar,
                    ui.id().with("seletor-atualizar"),
                    "ATUALIZAR",
                    TipoBotao::Secundario,
                    true,
                )
                .clicked()
                {
                    atualizar = true;
                }
                let g_dica =
                    painter.layout_no_wrap("Esc fecha".into(), regular(11.0), rotulo_terciario());
                painter.galley(
                    egui::pos2(rect.left() + PAD, y_rod + 15.0 - centro_visual(&g_dica)),
                    g_dica,
                    rotulo_terciario(),
                );
            });

        self.seletor.rolagem = rolagem;
        if atualizar {
            self.recarregar_discos();
        }
        if fechar {
            self.seletor.aberto = false;
        }
        if let Some(letra) = escolha {
            self.particao = letra;
            self.seletor.aberto = false;
            self.aviso = None;
        }
    }

    fn desenhar_status(&self, ui: &mut Ui, area: Rect, largura_max: f32) {
        let Some(aviso) = &self.aviso else { return };
        let painter = ui.painter().clone();
        let texto = aviso.texto();
        let cor = aviso.cor();
        let y = area.bottom() - 22.0;
        if ui.is_rect_visible(area) {
            let bolinha = Rect::from_min_size(egui::pos2(area.left(), y + 6.0), Vec2::splat(7.0));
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

/// Formata bytes em GiB no padrão curto ("476 GB", "14,4 GB").
fn gb_curto(bytes: u64) -> String {
    let gib = bytes as f64 / 1_073_741_824.0;
    if gib >= 100.0 {
        format!("{:.0} GB", gib)
    } else {
        format!("{:.1} GB", gib).replace('.', ",")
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
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.seletor.aberto {
                self.seletor.aberto = false;
            } else if self.secao != Secao::Inicio && self.trabalho.is_none() {
                self.secao = Secao::Inicio;
            }
        }
        if matches!(self.secao, Secao::Criar | Secao::Dual)
            && self.discos.is_none()
            && self.discos_erro.is_none()
        {
            self.carregar_discos();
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
        if self.seletor.aberto {
            self.desenhar_seletor(&ctx);
        }
    }
}
