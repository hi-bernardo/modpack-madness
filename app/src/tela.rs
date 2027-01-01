//! Desenho da janela: cada quadro é pintado a partir do estado, e as áreas
//! clicáveis são anotadas enquanto se pinta.

use crate::estado::{Acao, Estado};
use crate::pintor::{Cor, Lado, Pintor, Ret};
use madness::launchers::Launcher;
use std::collections::HashMap;

pub const LARGURA: f32 = 720.0;
pub const ALTURA: f32 = 452.0;

pub const FUNDO: u32 = 0x0F0C18;
const TEXTO: Cor = Cor(0xF5F2FB, 1.0);
const APAGADO: Cor = Cor(0xA59CBA, 1.0);
const BRANCO: u32 = 0xFFFFFF;
const ROXO: Cor = Cor(0x8B5CF6, 1.0);
const ROSA: Cor = Cor(0xEC4899, 1.0);
const VERDE: Cor = Cor(0x34D399, 1.0);
const AMARELO: Cor = Cor(0xFBBF24, 1.0);
const VERMELHO: Cor = Cor(0xF87171, 1.0);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Id {
    Cartao(usize),
    Pasta,
    Principal,
    Secundario,
    App,
    Registro,
    Botao(usize),
}

/// O que um botão de aviso faz.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ato {
    Fechar,
    Instalar { reparar: bool },
    EscolherExe,
    Site,
    Registro,
    Sair,
}

pub struct Modal {
    pub titulo: String,
    pub corpo: String,
    /// O primeiro é o recomendado.
    pub botoes: Vec<(String, Ato)>,
}

struct Particula {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    lado: f32,
    cor: Cor,
    vida: f32,
}

pub struct Tela {
    pub areas: Vec<(Ret, Id)>,
    pub sobre: Option<Id>,
    pub apertado: Option<Id>,
    pub foco: Option<Id>,
    pub modal: Option<Modal>,
    pub modal_aberto: bool,
    /// Falso quando o Windows está com as animações desligadas.
    pub animar: bool,
    valores: HashMap<(Id, u8), f32>,
    entrada: f32,
    modal_v: f32,
    barra: f32,
    relogio: f32,
    festa: Vec<Particula>,
    /// Algum valor ainda está mudando neste quadro.
    movendo: bool,
    dt: f32,
}

/// Desaceleração suave de 0 a 1.
fn suave(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Número pseudoaleatório fixo por índice, de 0 a 1.
fn sorte(i: usize, s: f32) -> f32 {
    ((i as f32 * 12.9898 + s * 78.233).sin() * 43758.547).fract().abs()
}

impl Tela {
    pub fn nova(animar: bool) -> Tela {
        Tela {
            areas: vec![],
            sobre: None,
            apertado: None,
            foco: None,
            modal: None,
            modal_aberto: false,
            animar,
            valores: HashMap::new(),
            entrada: if animar { 0.0 } else { 1.0 },
            modal_v: 0.0,
            barra: 0.0,
            relogio: 0.0,
            festa: vec![],
            movendo: true,
            dt: 0.0,
        }
    }

    pub fn avisar(&mut self, titulo: &str, corpo: &str, botoes: &[(&str, Ato)]) {
        self.modal = Some(Modal {
            titulo: titulo.into(),
            corpo: corpo.into(),
            botoes: botoes.iter().map(|(t, a)| (t.to_string(), *a)).collect(),
        });
        self.modal_aberto = true;
        self.foco = None;
    }

    pub fn festejar(&mut self) {
        if !self.animar {
            return;
        }
        let cores = [ROXO, ROSA, VERDE, AMARELO, Cor(0x38BDF8, 1.0)];
        self.festa = (0..90)
            .map(|i| {
                let ang = sorte(i, 1.0) * std::f32::consts::TAU;
                let v = 120.0 + sorte(i, 2.0) * 420.0;
                Particula {
                    x: LARGURA / 2.0,
                    y: 300.0,
                    vx: ang.cos() * v,
                    vy: ang.sin() * v - 260.0,
                    lado: 4.0 + sorte(i, 3.0) * 6.0,
                    cor: cores[i % cores.len()],
                    vida: 1.2 + sorte(i, 4.0),
                }
            })
            .collect();
    }

    /// Aproxima um valor do alvo, no mesmo ritmo em qualquer taxa de quadros.
    fn ir(&mut self, v: f32, alvo: f32, rapidez: f32) -> f32 {
        if !self.animar || (alvo - v).abs() < 0.002 {
            return alvo;
        }
        self.movendo = true;
        v + (alvo - v) * (1.0 - (-self.dt * rapidez).exp())
    }

    fn valor(&mut self, id: Id, qual: u8, alvo: f32) -> f32 {
        let v = self.valores.get(&(id, qual)).copied().unwrap_or(alvo);
        let n = self.ir(v, alvo, 14.0);
        self.valores.insert((id, qual), n);
        n
    }

    /// Anota a área e devolve (mouse em cima, apertado), de 0 a 1.
    fn toque(&mut self, id: Id, r: Ret, ativo: bool) -> (f32, f32) {
        if ativo {
            self.areas.push((r, id));
        }
        let sobre = ativo && self.sobre == Some(id);
        let h = self.valor(id, 0, f32::from(u8::from(sobre)));
        let a = self.valor(id, 1, f32::from(u8::from(sobre && self.apertado == Some(id))));
        (h, a)
    }

    fn anel(&self, p: &Pintor, id: Id, r: Ret, raio: f32) {
        if self.foco == Some(id) {
            p.borda(r.crescer(4.0), raio + 3.0, 2.0, Cor(BRANCO, 0.85));
        }
    }

    fn botao(&mut self, p: &Pintor, id: Id, r: Ret, texto: &str, forte: bool, ativo: bool) {
        let (h, a) = self.toque(id, r, ativo);
        let (cx, cy) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
        p.escala(cx, cy, 1.0 - 0.025 * a);
        let raio = 12.0;
        if forte && ativo {
            p.brilho(cx, cy + 10.0, r.2 * (0.5 + 0.08 * h), Cor(ROXO.0, 0.16 + 0.16 * h));
            let (e, d) = (ROXO.misturar(Cor(0xA78BFA, 1.0), h * 0.6), ROSA.misturar(Cor(0xF472B6, 1.0), h * 0.6));
            p.degrade(r, raio, (r.0, r.1), (r.0 + r.2, r.1 + r.3), &[(0.0, e), (1.0, d)]);
        } else {
            p.caixa(r, raio, Cor(BRANCO, if ativo { 0.07 + 0.07 * h } else { 0.04 }));
            p.borda(r, raio, 1.0, Cor(BRANCO, if ativo { 0.12 + 0.12 * h } else { 0.05 }));
        }
        let cor = if ativo { TEXTO } else { Cor(APAGADO.0, 0.55) };
        p.texto(texto, r, if forte { 16.0 } else { 14.0 }, 600, Lado::Centro, cor);
        self.anel(p, id, r, raio);
        p.escala(0.0, 0.0, 1.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn link(&mut self, p: &Pintor, id: Id, direita: f32, y: f32, texto: &str, cor: Cor, ativo: bool) -> f32 {
        let l = p.medir(texto, 12.5, 600, None).0 + 2.0;
        let r = Ret(direita - l, y, l, 22.0);
        let (h, _) = self.toque(id, r.crescer(3.0), ativo);
        let cor = if ativo { cor.misturar(Cor(BRANCO, 1.0), h * 0.7) } else { Cor(APAGADO.0, 0.5) };
        p.texto(texto, r, 12.5, 600, Lado::Direita, cor);
        p.caixa(Ret(r.0, r.1 + 20.0, r.2 * h, 1.0), 0.0, cor);
        self.anel(p, id, r, 4.0);
        direita - l
    }

    fn fundo(&self, p: &Pintor) {
        let t = self.relogio;
        p.degrade(Ret(0.0, 0.0, LARGURA, ALTURA), 0.0, (0.0, 0.0), (LARGURA, ALTURA), &[
            (0.0, Cor(0x1A1230, 1.0)),
            (0.55, Cor(FUNDO, 1.0)),
            (1.0, Cor(0x170D1F, 1.0)),
        ]);
        p.brilho(110.0 + (t * 0.21).sin() * 60.0, 40.0 + (t * 0.17).cos() * 30.0, 300.0, Cor(ROXO.0, 0.20));
        p.brilho(640.0 + (t * 0.16).cos() * 70.0, 430.0 + (t * 0.23).sin() * 30.0, 320.0, Cor(ROSA.0, 0.13));
        // Blocos subindo devagar.
        for i in 0..22 {
            let (a, b, c) = (sorte(i, 5.0), sorte(i, 6.0), sorte(i, 7.0));
            let lado = 4.0 + a * 9.0;
            let y = ALTURA + 20.0 - (b * ALTURA + t * (5.0 + a * 10.0)) % (ALTURA + 40.0);
            let x = c * LARGURA + (t * 0.4 + i as f32).sin() * 8.0;
            p.caixa(Ret(x, y, lado, lado), 2.0, Cor(if i % 3 == 0 { ROSA.0 } else { 0xA78BFA }, 0.05 + 0.07 * b));
        }
    }

    /// Aparecer em sequência ao abrir: devolve o deslocamento vertical do bloco.
    fn surgir(&self, p: &Pintor, ordem: f32) -> f32 {
        let v = suave(self.entrada * 1.9 - ordem * 0.18);
        p.opacidade.set(v);
        (1.0 - v) * 22.0
    }

    /// Pinta tudo. Devolve se é preciso continuar animando sem parar.
    pub fn pintar(&mut self, p: &Pintor, e: &Estado, dt: f32) -> bool {
        self.dt = dt.min(0.1);
        self.movendo = false;
        self.areas.clear();
        if self.animar {
            self.relogio += self.dt;
            if self.entrada < 1.0 {
                self.entrada = (self.entrada + self.dt * 1.3).min(1.0);
                self.movendo = true;
            }
        }
        self.fundo(p);
        self.cabecalho(p, e);
        self.cartoes(p, e);
        self.andamento(p, e);
        self.botoes(p, e);
        p.opacidade.set(1.0);
        self.confete(p);
        self.pintar_modal(p);
        self.movendo || e.trabalhando
    }

    fn cabecalho(&mut self, p: &Pintor, e: &Estado) {
        let y = self.surgir(p, 0.0);
        let salto = (self.relogio * 1.6).sin() * 2.0;
        p.brilho(64.0, 58.0 + y, 62.0, Cor(ROSA.0, 0.22));
        p.logo(Ret(32.0, 26.0 + y + salto, 64.0, 64.0), 16.0);
        p.borda(Ret(32.0, 26.0 + y + salto, 64.0, 64.0), 16.0, 1.0, Cor(BRANCO, 0.18));
        p.texto("Modpack Madness", Ret(114.0, 26.0 + y, 330.0, 38.0), 27.0, 700, Lado::Esquerda, TEXTO);
        p.texto("Minecraft 1.21.1 com NeoForge", Ret(114.0, 62.0 + y, 330.0, 22.0), 13.5, 400, Lado::Esquerda, APAGADO);

        let (texto, cor) = match (&e.arquivo, &e.consulta, &e.atual().versao) {
            (Some(a), ..) => (a.file_name().unwrap_or_default().to_string_lossy().into_owned(), AMARELO),
            (_, None, _) => ("Procurando atualização".into(), APAGADO),
            (_, Some(Err(_)), _) => ("Sem conexão".into(), VERMELHO),
            (_, Some(Ok(_)), v) => match (e.publicado(), v) {
                (None, _) => ("Em breve".into(), AMARELO),
                (Some(n), Some(v)) if *v == n.tag => (format!("{v} em dia"), VERDE),
                (Some(n), _) => (format!("{} disponível", n.tag), ROSA),
            },
        };
        let l = (p.medir(&texto, 13.0, 600, None).0 + 40.0).min(230.0);
        let r = Ret(688.0 - l, 42.0 + y, l, 30.0);
        p.caixa(r, 15.0, Cor(cor.0, 0.13));
        p.borda(r, 15.0, 1.0, Cor(cor.0, 0.35));
        let pulso = if e.consulta.is_none() { 0.5 + 0.5 * (self.relogio * 6.0).sin() } else { 1.0 };
        p.circulo(r.0 + 16.0, r.1 + 15.0, 4.0, Cor(cor.0, pulso));
        p.texto(&texto, Ret(r.0 + 27.0, r.1, r.2 - 38.0, r.3), 13.0, 600, Lado::Esquerda, TEXTO);
    }

    fn cartoes(&mut self, p: &Pintor, e: &Estado) {
        for (i, l) in [Launcher::Prism, Launcher::Sk].into_iter().enumerate() {
            let y = self.surgir(p, 1.0 + i as f32 * 0.6);
            let (id, s) = (Id::Cartao(i), &e.situacao[i]);
            let r = Ret(32.0 + i as f32 * 336.0, 116.0 + y, 320.0, 82.0);
            let (h, a) = self.toque(id, r, !e.trabalhando);
            let sel = self.valor(id, 2, f32::from(u8::from(e.launcher == l)));
            p.escala(r.0 + r.2 / 2.0, r.1 + r.3 / 2.0, 1.0 + 0.012 * h - 0.02 * a);
            p.caixa(r, 16.0, Cor(BRANCO, 0.045 + 0.03 * h));
            p.degrade(r, 16.0, (r.0, r.1), (r.0 + r.2, r.1 + r.3), &[
                (0.0, Cor(ROXO.0, 0.22 * sel)),
                (1.0, Cor(ROSA.0, 0.10 * sel)),
            ]);
            p.borda(r, 16.0, 1.0 + 0.6 * sel, Cor(BRANCO, 0.09 + 0.08 * h).misturar(Cor(0xA78BFA, 1.0), sel));
            let (ix, iy) = (r.0 + 18.0, r.1 + 19.0);
            if l == Launcher::Prism { prisma(p, ix, iy) } else { bloco(p, ix, iy) }
            p.texto(l.nome(), Ret(r.0 + 76.0, r.1 + 17.0, 196.0, 24.0), 16.0, 600, Lado::Esquerda, TEXTO);
            let (estado, cor) = match (&s.exe, &s.versao) {
                (None, _) => ("Não está neste PC".to_string(), AMARELO),
                (_, None) => ("Pronto para receber o modpack".into(), VERDE),
                (_, Some(v)) if v.is_empty() => ("Instalação incompleta".into(), AMARELO),
                (_, Some(v)) => (format!("Modpack {v} instalado"), VERDE),
            };
            p.circulo(r.0 + 80.0, r.1 + 52.0, 3.5, cor);
            p.texto(&estado, Ret(r.0 + 90.0, r.1 + 41.0, 214.0, 22.0), 12.5, 400, Lado::Esquerda, APAGADO);
            // Marca de escolhido.
            let (cx, cy) = (r.0 + r.2 - 26.0, r.1 + 29.0);
            p.circulo(cx, cy, 10.0, Cor(BRANCO, 0.08));
            p.circulo(cx, cy, 10.0 * sel, ROXO);
            let c = Cor(BRANCO, sel);
            p.linhas(&[(cx - 4.5, cy + 0.2), (cx - 1.2, cy + 3.6), (cx + 4.8, cy - 3.4)], 2.0, c);
            self.anel(p, id, r, 16.0);
            p.escala(0.0, 0.0, 1.0);
        }
        let y = self.surgir(p, 2.0);
        let fim = self.link(p, Id::Pasta, 688.0, 210.0 + y, "Mudar pasta", Cor(0xC4B5FD, 1.0), !e.trabalhando);
        let pasta = format!("Pasta: {}", e.dados().display());
        p.texto(&pasta, Ret(34.0, 210.0 + y, fim - 54.0, 22.0), 12.5, 400, Lado::Esquerda, Cor(APAGADO.0, 0.8));
    }

    fn andamento(&mut self, p: &Pintor, e: &Estado) {
        let y = self.surgir(p, 2.6);
        let r = Ret(32.0, 246.0 + y, 656.0, 86.0);
        p.caixa(r, 16.0, Cor(0x000000, 0.22));
        p.borda(r, 16.0, 1.0, Cor(BRANCO, 0.06));
        let fracao = if e.trabalhando { e.fracao() } else { Some(f32::from(u8::from(e.acao() == Acao::Jogar))) };
        let (titulo, sub) = if e.trabalhando {
            (e.etapa().to_string(), e.detalhe())
        } else {
            let (a, b) = frases(e);
            (a.into(), b)
        };
        p.texto(&titulo, Ret(50.0, r.1 + 12.0, 540.0, 24.0), 15.5, 600, Lado::Esquerda, TEXTO);
        let trilho = Ret(50.0, r.1 + 66.0, 620.0, 6.0);
        p.texto(&sub, Ret(50.0, r.1 + 36.0, 620.0, 22.0), 12.5, 400, Lado::Esquerda, APAGADO);
        p.caixa(trilho, 3.0, Cor(BRANCO, 0.08));
        let cores = |x0: f32, x1: f32| ([(0.0, ROXO), (1.0, ROSA)], (x0, trilho.1), (x1, trilho.1));
        match fracao {
            Some(f) => {
                // Ao trocar de etapa a barra volta na hora, sem andar para trás.
                self.barra = if f < self.barra - 0.3 { f } else { self.ir(self.barra, f, 8.0) };
                let l = trilho.2 * self.barra;
                if l > 1.0 {
                    let (c, a, b) = cores(trilho.0, trilho.0 + trilho.2);
                    p.degrade(Ret(trilho.0, trilho.1, l.max(6.0), 6.0), 3.0, a, b, &c);
                }
                if e.trabalhando {
                    p.brilho(trilho.0 + l, trilho.1 + 3.0, 16.0, Cor(ROSA.0, 0.7));
                    if self.animar {
                        let passo = (self.relogio * 0.6).fract() * l;
                        p.brilho(trilho.0 + passo, trilho.1 + 3.0, 10.0, Cor(BRANCO, 0.35));
                    }
                    let pc = format!("{}%", (self.barra * 100.0) as u32);
                    p.texto(&pc, Ret(590.0, r.1 + 12.0, 80.0, 24.0), 15.5, 700, Lado::Direita, TEXTO);
                }
            }
            None => {
                self.barra = 0.0;
                let t = if self.animar { (self.relogio * 0.7).fract() } else { 0.5 };
                let (a, b) = (suave(t * 1.4) * 1.0, suave((t - 0.25) * 1.34));
                let (x0, x1) = (trilho.0 + trilho.2 * b, trilho.0 + trilho.2 * a.min(1.0));
                let (c, i, f) = cores(x0, x1);
                p.degrade(Ret(x0, trilho.1, (x1 - x0).max(0.0), 6.0), 3.0, i, f, &c);
            }
        }
    }

    fn botoes(&mut self, p: &Pintor, e: &Estado) {
        let y = self.surgir(p, 3.2);
        let acao = e.acao();
        let nome = match (acao, e.launcher) {
            (Acao::Instalar, _) => "Instalar modpack",
            (Acao::Atualizar, _) => "Atualizar modpack",
            (Acao::Jogar, _) => "Jogar",
            (Acao::InstalarLauncher, Launcher::Prism) => "Instalar o Prism Launcher",
            (Acao::InstalarLauncher, Launcher::Sk) => "Instalar o SKLauncher",
            (Acao::Consultar, _) => "Verificar de novo",
        };
        let nome = if e.trabalhando { "Trabalhando…" } else { nome };
        let pode = !e.trabalhando && (e.consulta.is_some() || acao != Acao::Consultar);
        self.botao(p, Id::Principal, Ret(32.0, 350.0 + y, 456.0, 52.0), nome, true, pode);
        let r = Ret(504.0, 350.0 + y, 184.0, 52.0);
        if e.trabalhando {
            let pediu = e.prog.cancelar.load(std::sync::atomic::Ordering::Relaxed);
            self.botao(p, Id::Secundario, r, if pediu { "Cancelando…" } else { "Cancelar" }, false, !pediu);
        } else {
            let pode = e.tem_pacote() && e.atual().versao.is_some();
            self.botao(p, Id::Secundario, r, "Reparar", false, pode);
        }
        if e.app_velho && !e.trabalhando {
            let t = "Há uma versão nova deste app. Atualizar";
            let l = p.medir(t, 12.5, 600, None).0 + 2.0;
            self.link(p, Id::App, 34.0 + l, 416.0 + y, t, AMARELO, true);
        }
        self.link(p, Id::Registro, 688.0, 416.0 + y, "Ver registro", Cor(APAGADO.0, 0.8), true);
    }

    fn confete(&mut self, p: &Pintor) {
        let dt = self.dt;
        for f in &mut self.festa {
            f.vida -= dt;
            f.vy += 620.0 * dt;
            f.x += f.vx * dt;
            f.y += f.vy * dt;
            p.caixa(Ret(f.x, f.y, f.lado, f.lado), 1.5, Cor(f.cor.0, f.vida.clamp(0.0, 1.0)));
        }
        self.festa.retain(|f| f.vida > 0.0);
        self.movendo |= !self.festa.is_empty();
    }

    fn pintar_modal(&mut self, p: &Pintor) {
        self.modal_v = self.ir(self.modal_v, f32::from(u8::from(self.modal_aberto)), 16.0);
        if self.modal_v <= 0.0 {
            self.modal = None;
            return;
        }
        let Some(m) = self.modal.take() else { return };
        if self.modal_aberto {
            self.areas.clear();
        }
        let v = self.modal_v;
        p.opacidade.set(v);
        p.caixa(Ret(0.0, 0.0, LARGURA, ALTURA), 0.0, Cor(0x07050C, 0.72));
        let l = 440.0;
        let corpo = p.medir(&m.corpo, 13.5, 400, Some(l - 56.0)).1.min(170.0);
        let a = 70.0 + corpo + 20.0 + m.botoes.len() as f32 * 50.0 + 14.0;
        let desce = (1.0 - v) * 18.0;
        let r = Ret((LARGURA - l) / 2.0, (ALTURA - a) / 2.0 + desce, l, a);
        p.brilho(LARGURA / 2.0, r.1, 260.0, Cor(ROXO.0, 0.25));
        p.caixa(r, 20.0, Cor(0x1C1629, 1.0));
        p.borda(r, 20.0, 1.0, Cor(BRANCO, 0.14));
        p.texto(&m.titulo, Ret(r.0 + 28.0, r.1 + 22.0, l - 56.0, 30.0), 19.0, 700, Lado::Esquerda, TEXTO);
        p.paragrafo(&m.corpo, Ret(r.0 + 28.0, r.1 + 60.0, l - 56.0, corpo + 2.0), 13.5, APAGADO);
        let mut y = r.1 + 60.0 + corpo + 20.0;
        for (i, (texto, _)) in m.botoes.iter().enumerate() {
            self.botao(p, Id::Botao(i), Ret(r.0 + 28.0, y, l - 56.0, 42.0), texto, i == 0, self.modal_aberto);
            y += 50.0;
        }
        p.opacidade.set(1.0);
        self.modal = Some(m);
    }
}

fn frases(e: &Estado) -> (&'static str, String) {
    let nome = e.launcher.nome();
    match (e.acao(), &e.consulta) {
        (Acao::Jogar, Some(Err(_))) => ("Dá para jogar", "Sem conexão para procurar atualização agora.".into()),
        (Acao::Jogar, None) => ("Dá para jogar", "Procurando atualização…".into()),
        (Acao::Jogar, _) => ("Tudo pronto", format!("O botão abre o {nome} já no modpack.")),
        (Acao::Atualizar, _) => ("Tem atualização", "Só baixa o que mudou. Mundos, teclas e vídeo ficam como estão.".into()),
        (Acao::Instalar, _) if e.atual().exe.is_none() => {
            ("Vamos instalar tudo", format!("O {nome} não está neste PC. O app pode instalar junto."))
        }
        (Acao::Instalar, _) => ("Pronto para instalar", "Java, NeoForge e mods são preparados sozinhos.".into()),
        (_, None) => ("Um instante", "Procurando a versão mais nova do modpack…".into()),
        (_, Some(Err(erro))) => ("Não consegui consultar", erro.clone()),
        (_, Some(Ok(_))) => ("O modpack novo ainda não saiu", "Assim que for publicado, ele aparece aqui.".into()),
    }
}

/// Ícone do Prism: um prisma com três faces.
fn prisma(p: &Pintor, x: f32, y: f32) {
    p.caixa(Ret(x, y, 44.0, 44.0), 12.0, Cor(0x0B1120, 0.85));
    let (t, e, d, c) = ((x + 22.0, y + 8.0), (x + 7.0, y + 35.0), (x + 37.0, y + 35.0), (x + 22.0, y + 26.0));
    p.poligono(&[t, e, c], Cor(0x34D399, 1.0));
    p.poligono(&[t, d, c], Cor(0x38BDF8, 1.0));
    p.poligono(&[e, d, c], Cor(0xFBBF24, 1.0));
}

/// Ícone do SKLauncher: um bloco em perspectiva.
fn bloco(p: &Pintor, x: f32, y: f32) {
    p.caixa(Ret(x, y, 44.0, 44.0), 12.0, Cor(0x0B1120, 0.85));
    let (cx, cy) = (x + 22.0, y + 22.0);
    let (e, d) = (cx - 14.0, cx + 14.0);
    p.poligono(&[(cx, cy - 15.0), (d, cy - 7.5), (cx, cy), (e, cy - 7.5)], Cor(0x4ADE80, 1.0));
    p.poligono(&[(e, cy - 7.5), (cx, cy), (cx, cy + 15.0), (e, cy + 7.5)], Cor(0x92603A, 1.0));
    p.poligono(&[(d, cy - 7.5), (cx, cy), (cx, cy + 15.0), (d, cy + 7.5)], Cor(0x6B4226, 1.0));
}
