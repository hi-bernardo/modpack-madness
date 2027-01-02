//! Desenho da janela: cada quadro é pintado a partir do estado, e as áreas
//! clicáveis são anotadas enquanto se pinta.
//!
//! A identidade vem do desenho da lhama: as cores são as dele, tudo é reto e
//! chapado como pixel art, o andamento é o colar dela e os avisos são falas dela. Uma cor só chama a atenção,
//! a da ação principal e do andamento. Texto em dois tamanhos: 18 e 14.

use crate::estado::{Acao, Estado};
use crate::pintor::{Cor, Lado, Pintor, Ret, LHAMA};
use crate::sistema;
use madness::launchers::Launcher;
use std::collections::HashMap;
use std::time::Instant;

/// Cada pixel do desenho vira um quadrado de 7, e os 64 dão a altura da janela.
const PX: f32 = 7.0;
/// Colunas do desenho que aparecem: a lhama inteira e o que a mão dela quase alcança.
const COLUNAS: (usize, usize) = (18, 54);
const ARTE: f32 = (COLUNAS.1 - COLUNAS.0) as f32 * PX;

pub const LARGURA: f32 = 720.0;
pub const ALTURA: f32 = 64.0 * PX;
/// Margens da coluna da direita.
const E: f32 = ARTE + 28.0;
const D: f32 = LARGURA - 28.0;
const L: f32 = D - E;

/// Azul do céu do desenho; também é a cor da barra de título.
pub const FUNDO: u32 = 0x0F1233;
const NOITE: Cor = Cor(FUNDO, 1.0);
const LA: Cor = Cor(0xF4E2B5, 1.0);
/// Fundo dos balões de fala.
const PAPEL: Cor = Cor(0xFFF6DC, 1.0);
const LA_ESCURA: Cor = Cor(0xDFC48F, 1.0);
const MARROM: Cor = Cor(0x6A4B3C, 1.0);
const TIJOLO: Cor = Cor(0xB23A2E, 1.0);
const TIJOLO_ESCURO: Cor = Cor(0x741F22, 1.0);
/// Contas do colar.
const QUANTAS: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Id {
    Cartao(usize),
    Pasta,
    Principal,
    Secundario,
    App,
    Avisar,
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
    /// Segundos desde que a janela abriu.
    relogio: f32,
    modal_v: f32,
    barra: f32,
    /// Segundos que restam da onda no colar quando um trabalho termina.
    festa: f32,
    /// Quando o som da cabra começou.
    canto: Option<Instant>,
    /// Pixels escuros das lentes dos óculos, por onde passa o reflexo.
    lentes: Vec<(usize, usize)>,
    /// Algum valor ainda está mudando neste quadro.
    movendo: bool,
    dt: f32,
}

/// Volume de `cabra.wav` a cada 50 ms, de 0 a 9.
const CANTO: &[u8] = b"0233346884666865665678976876776653300";

/// Quantos pixels a língua estica e quanto a ponta vai para o lado, `t` segundos após o som começar.
fn lingua(t: f32) -> Option<(usize, i32)> {
    let volume = f32::from(CANTO.get((t / 0.05) as usize)? - b'0') / 9.0;
    // O tremor do berro, por cima do volume.
    let estica = volume * 3.2 + (t * 44.0).sin() * 0.9 * volume;
    Some((estica.round().clamp(0.0, 4.0) as usize, (t * 22.0).sin().round() as i32))
}

/// Desaceleração suave de 0 a 1.
fn suave(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Passa um pouco do ponto e volta, de 0 a 1.
fn mola(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}

fn lentes() -> Vec<(usize, usize)> {
    let escuro = |x: usize, y: usize| LHAMA[(y * 64 + x) * 4..][..3].iter().map(|c| *c as u32).sum::<u32>() < 260;
    (20..27).flat_map(|y| (COLUNAS.0 + 1..42).map(move |x| (x, y))).filter(|(x, y)| escuro(*x, *y)).collect()
}

/// Letras do título, 5 por 7.
fn letra(c: char) -> [u8; 7] {
    match c {
        'M' => [0b10001, 0b11011, 0b11111, 0b10101, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b11011, 0b10001, 0b10001, 0b10001, 0b11011, 0b01110],
        'D' => [0b11110, 0b11011, 0b10001, 0b10001, 0b10001, 0b11011, 0b11110],
        'P' => [0b11110, 0b11011, 0b10001, 0b11011, 0b11110, 0b11000, 0b11000],
        'A' => [0b01110, 0b11011, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'C' => [0b01111, 0b11000, 0b10000, 0b10000, 0b10000, 0b11000, 0b01111],
        'K' => [0b10011, 0b10110, 0b11100, 0b11000, 0b11100, 0b10110, 0b10011],
        'N' => [0b10001, 0b11001, 0b11101, 0b10111, 0b10011, 0b10001, 0b10001],
        'E' => [0b11111, 0b11000, 0b11000, 0b11110, 0b11000, 0b11000, 0b11111],
        'S' => [0b01111, 0b11000, 0b11000, 0b01110, 0b00011, 0b00011, 0b11110],
        _ => [0; 7],
    }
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
            relogio: 0.0,
            modal_v: 0.0,
            barra: 0.0,
            festa: 0.0,
            canto: None,
            lentes: lentes(),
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

    /// A língua mexe enquanto o som toca.
    pub fn cantar(&mut self) {
        self.canto = Some(Instant::now());
    }

    pub fn festejar(&mut self) {
        self.festa = 1.6;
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
        let n = self.ir(v, alvo, 20.0);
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

    fn anel(&self, p: &Pintor, id: Id, r: Ret, c: Cor) {
        if self.foco == Some(id) {
            p.borda(r.crescer(5.0), 2.0, c);
        }
    }

    /// Bloco que afunda ao ser apertado.
    fn botao(&mut self, p: &Pintor, id: Id, r: Ret, texto: &str, ativo: bool) {
        let (h, a) = self.toque(id, r, ativo);
        let fundo = 5.0;
        let (cima, baixo, letra) = if ativo {
            (TIJOLO.misturar(Cor(0xCB4A38, 1.0), h), TIJOLO_ESCURO, LA)
        } else {
            (LA_ESCURA, LA_ESCURA, MARROM)
        };
        p.caixa(r, baixo);
        let topo = Ret(r.0, r.1 + if ativo { a * (fundo - 1.0) } else { 0.0 }, r.2, r.3 - fundo);
        p.caixa(topo, cima);
        p.texto(texto, topo, 18.0, 600, Lado::Centro, letra);
        self.anel(p, id, r, NOITE);
    }

    #[allow(clippy::too_many_arguments)]
    /// Botão só de contorno, que se preenche com o mouse em cima.
    fn vazado(&mut self, p: &Pintor, id: Id, r: Ret, texto: &str, cor: Cor, papel: Cor, ativo: bool) {
        let (h, _) = self.toque(id, r, ativo);
        let cor = if ativo { cor } else { papel.misturar(cor, 0.35) };
        p.borda(r, 2.0, cor);
        p.caixa(Ret(r.0, r.1 + r.3 * (1.0 - h), r.2, r.3 * h), cor);
        p.texto(texto, r, 14.0, 600, Lado::Centro, cor.misturar(papel, h));
        self.anel(p, id, r, cor);
    }

    #[allow(clippy::too_many_arguments)]
    /// Texto clicável com sublinhado. `x` é a ponta do lado escolhido. Devolve a largura.
    fn link(&mut self, p: &Pintor, id: Id, x: f32, y: f32, lado: Lado, texto: &str, ativo: bool) -> f32 {
        let l = p.medir(texto, 14.0, 600, None).0 + 2.0;
        let r = Ret(if lado == Lado::Direita { x - l } else { x }, y, l, 20.0);
        let (h, _) = self.toque(id, r.crescer(3.0), ativo);
        let cor = if ativo { NOITE.misturar(TIJOLO, h) } else { LA.misturar(MARROM, 0.5) };
        p.texto(texto, r, 14.0, 600, lado, cor);
        p.caixa(Ret(r.0, r.1 + 19.0, r.2, 1.0 + h), cor);
        self.anel(p, id, r, NOITE);
        l
    }

    /// Pinta tudo. Devolve se é preciso continuar animando sem parar.
    pub fn pintar(&mut self, p: &Pintor, e: &Estado, dt: f32) -> bool {
        self.dt = dt.min(0.1);
        self.movendo = false;
        self.areas.clear();
        self.relogio += if self.animar { self.dt } else { 100.0 };
        self.festa = if self.animar { (self.festa - self.dt).max(0.0) } else { 0.0 };
        self.movendo |= self.festa > 0.0 || (self.animar && self.relogio < 1.6);

        p.caixa(Ret(0.0, 0.0, LARGURA, ALTURA), LA);
        self.arte(p);
        self.titulo(p);
        self.versao(p, e);
        self.launchers(p, e);
        self.andamento(p, e);
        self.botoes(p, e);
        self.fala(p);
        (self.animar && (self.movendo || e.trabalhando)) || self.canto.is_some()
    }

    /// Redesenha a ponta da língua mais embaixo, com os pixels do próprio desenho.
    fn lingua(&mut self, p: &Pintor) {
        let Some(inicio) = self.canto else { return };
        let Some((n, lado)) = lingua(inicio.elapsed().as_secs_f32()) else {
            self.canto = None;
            return;
        };
        self.movendo = true;
        let linha = |de: usize, para: usize, colunas: std::ops::Range<usize>, dx: i32| {
            for x in colunas {
                let c = &LHAMA[(de * 64 + x) * 4..];
                let cor = Cor(u32::from(c[2]) << 16 | u32::from(c[1]) << 8 | u32::from(c[0]), 1.0);
                let col = (x - COLUNAS.0) as f32 + dx as f32;
                p.caixa(Ret(col * PX, para as f32 * PX, PX + 0.3, PX + 0.3), cor);
            }
        };
        if n == 0 {
            return;
        }
        // Na imagem, a linha 39 é o meio da língua, a 40 a ponta e a 41 o contorno.
        for i in 0..n {
            linha(39, 40 + i, 30..35, if i > 0 { lado } else { 0 });
        }
        let dx = if n > 1 { lado } else { 0 };
        linha(40, 40 + n, 31..34, dx);
        linha(41, 41 + n, 31..34, dx);
    }

    fn arte(&mut self, p: &Pintor) {
        let de = Ret(COLUNAS.0 as f32, 0.0, (COLUNAS.1 - COLUNAS.0) as f32, 64.0);
        p.lhama(de, Ret(0.0, 0.0, ARTE, ALTURA));
        self.lingua(p);
        // Um reflexo cruza os óculos ao abrir e quando algo termina.
        let passo = if self.festa > 0.0 { 1.6 - self.festa } else { self.relogio - 0.5 } * 40.0;
        let passo = passo as i32;
        for (x, y) in &self.lentes {
            let d = passo - (*x as i32 - COLUNAS.0 as i32) - (26 - *y as i32);
            if (0..3).contains(&d) {
                let r = Ret((x - COLUNAS.0) as f32 * PX, *y as f32 * PX, PX, PX);
                p.caixa(r, Cor(0xC9DEE2, if d == 1 { 1.0 } else { 0.55 }));
            }
        }
    }

    /// As letras caem uma a uma quando a janela abre.
    fn titulo(&self, p: &Pintor) {
        let t = 5.0;
        for (linha, palavra) in ["MODPACK", "MADNESS"].into_iter().enumerate() {
            for (i, c) in palavra.chars().enumerate() {
                let v = mola((self.relogio - 0.05 * (i + linha * 3) as f32) / 0.45);
                let (x, y) = (E + i as f32 * 6.0 * t, 26.0 + linha as f32 * 43.0 - ((1.0 - v) * 90.0).round());
                for (ly, bits) in letra(c).into_iter().enumerate() {
                    // Pixels vizinhos viram uma faixa só, para não aparecer emenda.
                    let mut lx = 0;
                    while lx < 5 {
                        let n = (lx..5).take_while(|b| bits >> (4 - b) & 1 == 1).count();
                        if n > 0 {
                            p.caixa(Ret(x + lx as f32 * t, y + ly as f32 * t, n as f32 * t, t + 0.3), NOITE);
                        }
                        lx += n.max(1);
                    }
                }
            }
        }
    }

    fn versao(&self, p: &Pintor, e: &Estado) {
        let (cima, baixo) = match (&e.arquivo, &e.consulta, &e.atual().versao) {
            (Some(a), ..) => {
                (a.file_name().unwrap_or_default().to_string_lossy().into_owned(), "arquivo de teste")
            }
            (_, None, _) => ("…".into(), "procurando versão"),
            (_, Some(Err(_)), _) => ("?".into(), "sem conexão"),
            (_, Some(Ok(_)), v) => match (e.publicado(), v) {
                (None, _) => ("em breve".into(), "modpack novo"),
                (Some(n), Some(v)) if *v == n.tag => (v.clone(), "em dia"),
                (Some(n), _) => (n.tag.clone(), "disponível"),
            },
        };
        p.texto(&cima, Ret(E + 222.0, 68.0, L - 222.0, 22.0), 18.0, 600, Lado::Direita, NOITE);
        p.texto(baixo, Ret(E + 222.0, 88.0, L - 222.0, 18.0), 14.0, 400, Lado::Direita, MARROM);
    }

    fn launchers(&mut self, p: &Pintor, e: &Estado) {
        let (y0, a) = (124.0, 44.0);
        // Uma faixa só, que desliza até o escolhido.
        let onde = self.valor(Id::Cartao(0), 2, e.launcher as usize as f32);
        let faixa = y0 + onde * a;
        for i in 0..2 {
            let r = Ret(E, y0 + i as f32 * a, L, a);
            let (h, _) = self.toque(Id::Cartao(i), r, !e.trabalhando);
            p.caixa(r, LA.misturar(LA_ESCURA, 0.25 + 0.5 * h));
        }
        p.caixa(Ret(E, faixa, L, a), NOITE);
        p.borda(Ret(E, y0, L, a * 2.0), 2.0, NOITE);
        for (i, l) in [Launcher::Prism, Launcher::Sk].into_iter().enumerate() {
            let r = Ret(E, y0 + i as f32 * a, L, a);
            let s = &e.situacao[i];
            let sel = 1.0 - (onde - i as f32).abs().min(1.0);
            let h = self.valores.get(&(Id::Cartao(i), 0)).copied().unwrap_or(0.0);
            let texto = NOITE.misturar(LA, sel);
            // Quadradinho de escolha, que enche.
            let q = Ret(r.0 + 16.0, r.1 + 16.0, 12.0, 12.0);
            p.borda(q, 2.0, texto);
            p.caixa(q.crescer(-6.0 + 6.0 * sel), LA);
            p.texto(l.nome(), Ret(r.0 + 42.0 + 3.0 * h, r.1, 150.0, a), 18.0, 600, Lado::Esquerda, texto);
            let estado = match (&s.exe, &s.versao) {
                (None, _) => "não está neste PC".to_string(),
                (_, None) => "sem o modpack".into(),
                (_, Some(v)) if v.is_empty() => "instalação incompleta".into(),
                (_, Some(v)) => format!("modpack {v}"),
            };
            let cor = MARROM.misturar(LA_ESCURA, sel);
            p.texto(&estado, Ret(r.0 + 196.0, r.1, L - 212.0, a), 14.0, 400, Lado::Direita, cor);
            self.anel(p, Id::Cartao(i), r, TIJOLO);
        }
        let l = self.link(p, Id::Pasta, D, 220.0, Lado::Direita, "Mudar pasta", !e.trabalhando);
        // Mais curto, e é como o Windows aceita o caminho.
        let pasta = e.dados().display().to_string();
        let pasta = pasta.replace(&*sistema::pasta("APPDATA").to_string_lossy(), "%APPDATA%");
        p.texto(&pasta, Ret(E, 220.0, L - l - 16.0, 20.0), 14.0, 400, Lado::Esquerda, MARROM);
    }

    fn andamento(&mut self, p: &Pintor, e: &Estado) {
        let (titulo, sub) = if e.trabalhando {
            (e.etapa().to_string(), e.detalhe())
        } else {
            let (a, b) = frases(e);
            (a.into(), b)
        };
        let fracao = if e.trabalhando { e.fracao() } else { Some(f32::from(u8::from(e.acao() == Acao::Jogar))) };
        p.texto(&titulo, Ret(E, 256.0, L - 60.0, 24.0), 18.0, 600, Lado::Esquerda, NOITE);
        p.texto(&sub, Ret(E, 279.0, L, 20.0), 14.0, 400, Lado::Esquerda, MARROM);
        if let (true, Some(_)) = (e.trabalhando, fracao) {
            let pc = format!("{}%", (self.barra * 100.0) as u32);
            p.texto(&pc, Ret(D - 60.0, 256.0, 60.0, 24.0), 18.0, 600, Lado::Direita, NOITE);
        }
        self.barra = match fracao {
            // Ao trocar de etapa o colar esvazia na hora, sem andar para trás.
            Some(f) if f < self.barra - 0.3 => f,
            Some(f) => self.ir(self.barra, f, 9.0),
            None => 0.0,
        };
        // O colar: um fio com contas quadradas, que vão ganhando cor.
        let (y, passo) = (317.0, (L - 14.0) / (QUANTAS - 1) as f32);
        p.caixa(Ret(E, y - 1.0, L, 2.0), NOITE);
        for i in 0..QUANTAS {
            let x = E + 7.0 + i as f32 * passo;
            let cheia = (self.barra * QUANTAS as f32 - i as f32).clamp(0.0, 1.0);
            let onda = |centro: f32, largura: f32| (1.0 - ((i as f32 - centro) / largura).abs()).max(0.0);
            let salto = if fracao.is_none() {
                // Sem saber quanto falta, um balanço corre pelo fio.
                onda((self.relogio * 20.0) % (QUANTAS as f32 + 8.0) - 4.0, 4.0) * 7.0
            } else if self.festa > 0.0 {
                onda((1.6 - self.festa) * 22.0 - 3.0, 4.0) * 9.0
            } else if cheia > 0.0 && cheia < 1.0 && e.trabalhando && self.animar {
                ((self.relogio * 9.0).sin() * 2.0).abs()
            } else {
                0.0
            };
            let c = Ret(x - 7.0, y - 7.0 - salto, 14.0, 14.0);
            p.caixa(c, NOITE);
            p.caixa(c.crescer(-2.0), LA_ESCURA);
            let cor = TIJOLO;
            p.caixa(c.crescer(-7.0 + 5.0 * cheia), cor);
            if cheia >= 1.0 {
                p.caixa(Ret(c.0 + 3.0, c.1 + 3.0, 3.0, 3.0), LA);
            }
        }
    }

    fn botoes(&mut self, p: &Pintor, e: &Estado) {
        let acao = e.acao();
        let nome = match (acao, e.launcher) {
            (Acao::Instalar, _) => "Instalar modpack",
            (Acao::Atualizar, _) => "Atualizar modpack",
            (Acao::Jogar, _) => "Jogar",
            (Acao::InstalarLauncher, Launcher::Prism) => "Instalar o Prism Launcher",
            (Acao::InstalarLauncher, Launcher::Sk) => "Instalar o SKLauncher",
            (Acao::Consultar, _) => "Verificar de novo",
        };
        let nome = if e.trabalhando { "Aguarde" } else { nome };
        let pode = !e.trabalhando && (e.consulta.is_some() || acao != Acao::Consultar);
        self.botao(p, Id::Principal, Ret(E, 346.0, L - 132.0, 52.0), nome, pode);
        let (texto, pode) = if e.trabalhando {
            let pediu = e.prog.cancelar.load(std::sync::atomic::Ordering::Relaxed);
            (if pediu { "Cancelando" } else { "Cancelar" }, !pediu)
        } else {
            ("Reparar", e.tem_pacote() && e.atual().versao.is_some())
        };
        self.vazado(p, Id::Secundario, Ret(D - 120.0, 346.0, 120.0, 52.0), texto, NOITE, LA, pode);
        if e.app_velho && !e.trabalhando {
            self.link(p, Id::App, E, 412.0, Lado::Esquerda, "Atualizar este app", true);
        } else if e.tem_modpack() {
            let t = if e.avisar { "Avisar atualizações: sim" } else { "Avisar atualizações: não" };
            self.link(p, Id::Avisar, E, 412.0, Lado::Esquerda, t, true);
        }
        self.link(p, Id::Registro, D, 412.0, Lado::Direita, "Ver registro", true);
    }

    /// Os avisos são balões que saem da boca da lhama.
    fn fala(&mut self, p: &Pintor) {
        self.modal_v = self.ir(self.modal_v, f32::from(u8::from(self.modal_aberto)), 18.0);
        if self.modal_v <= 0.0 {
            self.modal = None;
            return;
        }
        let Some(m) = self.modal.take() else { return };
        if self.modal_aberto {
            self.areas.clear();
        }
        let v = suave(self.modal_v);
        let (x, l) = (ARTE - 28.0, LARGURA - ARTE + 12.0);
        let dentro = l - 52.0;
        let corpo = p.medir(&m.corpo, 14.0, 400, Some(dentro)).1.min(190.0);
        let a = 62.0 + corpo + 18.0 + 52.0 + (m.botoes.len() - 1) as f32 * 46.0 + 20.0;
        // A boca fica perto da linha 36 do desenho.
        let boca = (14.0 * PX, 36.0 * PX);
        let y = (boca.1 - a / 2.0).clamp(14.0, (ALTURA - a - 14.0).max(14.0));
        p.caixa(Ret(ARTE, 0.0, LARGURA - ARTE, ALTURA), Cor(LA.0, 0.82 * v));
        p.escala(boca.0, boca.1, 0.25 + 0.75 * v);
        p.opacidade.set(v);
        let r = Ret(x, y, l, a);
        p.caixa(Ret(r.0 + 7.0, r.1 + 7.0, r.2, r.3), LA_ESCURA.misturar(MARROM, 0.5));
        p.caixa(r, NOITE);
        // Rabicho em degraus, no tamanho dos pixels do desenho, primeiro o contorno.
        let degraus = |folga: f32, cor: Cor| {
            for i in 0..6 {
                let n = i as f32;
                let alto = 42.0 - n * PX - 2.0 * folga;
                p.caixa(Ret(x - (n + 1.0) * PX + folga, boca.1 - 21.0 + n * PX + folga, PX + 0.3, alto), cor);
            }
        };
        degraus(-3.0, NOITE);
        p.caixa(r.crescer(-3.0), PAPEL);
        degraus(3.0, PAPEL);
        let xx = x + 26.0;
        p.texto(&m.titulo, Ret(xx, y + 18.0, dentro, 32.0), 18.0, 600, Lado::Esquerda, NOITE);
        p.paragrafo(&m.corpo, Ret(xx, y + 56.0, dentro, corpo + 2.0), 14.0, MARROM);
        let mut by = y + 62.0 + corpo + 14.0;
        for (i, (texto, _)) in m.botoes.iter().enumerate() {
            if i == 0 {
                self.botao(p, Id::Botao(i), Ret(xx, by, dentro, 46.0), texto, self.modal_aberto);
                by += 54.0;
            } else {
                self.vazado(p, Id::Botao(i), Ret(xx, by, dentro, 38.0), texto, NOITE, PAPEL, self.modal_aberto);
                by += 46.0;
            }
        }
        p.opacidade.set(1.0);
        p.escala(0.0, 0.0, 1.0);
        self.modal = Some(m);
    }
}

fn frases(e: &Estado) -> (&'static str, String) {
    let nome = e.launcher.nome();
    match (e.acao(), &e.consulta) {
        (Acao::Jogar, Some(Err(_))) => ("Modpack instalado", "Sem internet para procurar atualização, mas dá para jogar.".into()),
        (Acao::Jogar, None) => ("Modpack instalado", "Procurando atualização…".into()),
        (Acao::Jogar, _) => ("Modpack em dia", format!("Jogar abre o {nome} no modpack.")),
        (Acao::Atualizar, _) => ("Atualização disponível", "Mundos, teclas e vídeo ficam como estão.".into()),
        (Acao::Instalar, _) if e.atual().exe.is_none() => {
            ("Modpack não instalado", format!("O {nome} também falta. O app pode baixá-lo."))
        }
        (Acao::Instalar, _) => ("Modpack não instalado", "O app prepara o Java, o NeoForge e os mods.".into()),
        (_, None) => ("Procurando o modpack", "Consultando a versão publicada…".into()),
        (_, Some(Err(erro))) => ("Não deu para consultar a versão", erro.clone()),
        (_, Some(Ok(_))) => ("Modpack ainda não publicado", "Quando sair, a instalação aparece aqui.".into()),
    }
}
