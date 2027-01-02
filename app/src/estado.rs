//! Estado do app e os trabalhos que rodam fora da janela.

use crate::{notificacao, sistema};
use madness::instalar::{gravar_arquivo, Manifesto};
use madness::launchers::{Fonte, Launcher, Trabalho, MAVEN};
use madness::pacote::{self, Publicado, Versao};
use madness::rede::{sha256_arquivo, Hash, Rede};
use madness::{java, Progresso, Res, CANCELADO};
use serde_json::{json, Value};
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Instant;

/// Endereço das releases. Só a compilação de teste aceita outro, com http simples.
pub fn consulta() -> (Res<Rede>, String) {
    match std::env::var("MADNESS_API") {
        Ok(api) if cfg!(debug_assertions) => (Rede::para_teste(), api),
        _ => (Rede::nova(), pacote::API.into()),
    }
}

pub fn arquivo_registro() -> PathBuf {
    sistema::pasta_do_app().join("registro.txt")
}

/// Anota no registro, para dar para descobrir o que houve no PC de um amigo.
/// A pasta do usuário é trocada por %USERPROFILE%, para o nome dele não ir junto.
pub fn registrar(s: &str) {
    let casa = sistema::pasta("USERPROFILE").to_string_lossy().into_owned();
    let mut s = s.to_string();
    if !casa.is_empty() {
        s = s.replace(&casa, "%USERPROFILE%").replace(&casa.replace('\\', "\\\\"), "%USERPROFILE%");
    }
    let arq = arquivo_registro();
    let _ = std::fs::create_dir_all(sistema::pasta_do_app());
    if std::fs::metadata(&arq).is_ok_and(|m| m.len() > 200_000) {
        let _ = std::fs::remove_file(&arq);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(arq) {
        let _ = writeln!(f, "{} {s}", madness::launchers::agora_iso());
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Acao {
    Instalar,
    Atualizar,
    Jogar,
    InstalarLauncher,
    Consultar,
}

pub enum Aviso {
    Consulta(Res<Publicado>, bool),
    Pacote(Res<String>),
    App(Res<PathBuf>),
}

/// O que há no PC para cada launcher. Guardado para não ler o disco a cada quadro.
#[derive(Default, Clone)]
pub struct Situacao {
    pub exe: Option<PathBuf>,
    /// Versão do modpack; vazia se a instalação parou no meio.
    pub versao: Option<String>,
}

#[derive(Default)]
struct Escolha {
    dados: Option<PathBuf>,
    exe: Option<PathBuf>,
}

pub struct Estado {
    pub launcher: Launcher,
    escolhas: [Escolha; 2],
    pub situacao: [Situacao; 2],
    pub consulta: Option<Res<Publicado>>,
    pub app_velho: bool,
    /// O jogador quer o aviso do Windows quando sair versão nova.
    pub avisar: bool,
    /// Um .mrpack arrastado para o app, para testar antes de publicar.
    pub arquivo: Option<PathBuf>,
    pub trabalhando: bool,
    pub prog: Arc<Progresso>,
    avisos: Vec<Receiver<Aviso>>,
    etapa: String,
    /// Medição de velocidade: instante, bytes e média em bytes por segundo.
    medida: (Instant, u64),
    pub velocidade: f64,
}

fn arquivo_config() -> PathBuf {
    sistema::pasta_do_app().join("config.json")
}

/// Roda fora da janela. Um erro inesperado vira mensagem em vez de derrubar o app.
fn protegido<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("Erro inesperado no app. Tente de novo.".into()))
}

impl Estado {
    pub fn carregar(arquivo: Option<PathBuf>) -> Estado {
        let c: Value =
            std::fs::read(arquivo_config()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let caminho = |k: &str| c[k].as_str().map(PathBuf::from);
        let mut e = Estado {
            launcher: Launcher::Prism,
            escolhas: [
                Escolha { dados: caminho("prism"), exe: caminho("prism_exe") },
                Escolha { dados: caminho("sk"), exe: caminho("sk_exe") },
            ],
            situacao: Default::default(),
            consulta: None,
            app_velho: false,
            avisar: notificacao::ligado(),
            arquivo,
            trabalhando: false,
            prog: Arc::default(),
            avisos: vec![],
            etapa: String::new(),
            medida: (Instant::now(), 0),
            velocidade: 0.0,
        };
        e.olhar_pc();
        let tem = |l: Launcher| e.situacao[l as usize].exe.is_some();
        if c["launcher"] == "sk" || (c["launcher"].is_null() && !tem(Launcher::Prism) && tem(Launcher::Sk)) {
            e.launcher = Launcher::Sk;
        }
        e
    }

    pub fn salvar(&self) {
        let t = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned());
        let [p, s] = &self.escolhas;
        let v = json!({
            "launcher": if self.launcher == Launcher::Sk { "sk" } else { "prism" },
            "prism": t(&p.dados), "prism_exe": t(&p.exe), "sk": t(&s.dados), "sk_exe": t(&s.exe),
        });
        let _ = gravar_arquivo(&arquivo_config(), v.to_string().as_bytes());
    }

    pub fn dados_de(&self, l: Launcher) -> PathBuf {
        self.escolhas[l as usize].dados.clone().unwrap_or_else(|| sistema::dados_padrao(l))
    }

    pub fn dados(&self) -> PathBuf {
        self.dados_de(self.launcher)
    }

    pub fn atual(&self) -> &Situacao {
        &self.situacao[self.launcher as usize]
    }

    pub fn olhar_pc(&mut self) {
        for l in [Launcher::Prism, Launcher::Sk] {
            let dados = self.dados_de(l);
            let escolhido = self.escolhas[l as usize].exe.clone().filter(|e| e.is_file());
            self.situacao[l as usize] = Situacao {
                exe: escolhido.or_else(|| sistema::executavel(l, &dados)),
                versao: Manifesto::ler(&l.jogo(&dados)).map(|m| m.versao),
            };
        }
    }

    pub fn escolher_dados(&mut self, pasta: PathBuf) {
        self.escolhas[self.launcher as usize].dados = Some(pasta);
        self.salvar();
        self.olhar_pc();
    }

    pub fn escolher_exe(&mut self, exe: PathBuf) {
        // O Prism portátil guarda as instâncias ao lado do programa.
        if let (Launcher::Prism, Some(p)) = (self.launcher, exe.parent()) {
            if ["portable.txt", "prismlauncher.cfg", "instances"].iter().any(|n| p.join(n).exists()) {
                self.escolhas[0].dados = Some(p.into());
            }
        }
        self.escolhas[self.launcher as usize].exe = Some(exe);
        self.salvar();
        self.olhar_pc();
    }

    pub fn publicado(&self) -> Option<&Versao> {
        self.consulta.as_ref()?.as_ref().ok()?.pacote.as_ref()
    }

    /// O GitHub confirmou que não há app mais novo que este.
    pub fn app_em_dia(&self) -> bool {
        !self.app_velho && matches!(&self.consulta, Some(Ok(p)) if p.app.is_some())
    }

    pub fn tem_modpack(&self) -> bool {
        self.situacao.iter().any(|s| s.versao.is_some())
    }

    pub fn tem_pacote(&self) -> bool {
        self.arquivo.is_some() || self.publicado().is_some()
    }

    pub fn acao(&self) -> Acao {
        let s = self.atual();
        match (&s.versao, self.publicado()) {
            (Some(_), _) if self.arquivo.is_some() => Acao::Atualizar,
            (None, _) if self.arquivo.is_some() => Acao::Instalar,
            (Some(v), Some(p)) if *v != p.tag => Acao::Atualizar,
            (Some(v), _) if !v.is_empty() => Acao::Jogar,
            (None, Some(_)) => Acao::Instalar,
            _ if s.exe.is_none() => Acao::InstalarLauncher,
            _ => Acao::Consultar,
        }
    }

    pub fn consultar(&mut self) {
        self.consulta = None;
        let (tx, rx) = channel();
        self.avisos.push(rx);
        std::thread::spawn(move || {
            let r = protegido(|| {
                let (rede, api) = consulta();
                pacote::consultar(&rede?.impaciente(), &api)
            });
            // O app está velho se o publicado tiver outro hash.
            let velho = match &r {
                Ok(Publicado { app: Some(Versao { hash: Some(Hash::Sha256(h)), .. }), .. }) => std::env::current_exe()
                    .ok()
                    .and_then(|e| sha256_arquivo(&e))
                    .is_some_and(|eu| !eu.eq_ignore_ascii_case(h)),
                _ => false,
            };
            let _ = tx.send(Aviso::Consulta(r, velho));
        });
    }

    fn comecar(&mut self) -> (std::sync::mpsc::Sender<Aviso>, Arc<Progresso>) {
        let (tx, rx) = channel();
        self.avisos.push(rx);
        self.prog = Arc::default();
        self.trabalhando = true;
        self.medida = (Instant::now(), 0);
        self.velocidade = 0.0;
        (tx, self.prog.clone())
    }

    /// Instala o launcher se faltar e, se houver pacote, instala, atualiza ou repara.
    pub fn instalar(&mut self, reparar: bool) {
        let (versao, arquivo) = (self.publicado().cloned(), self.arquivo.clone());
        let (launcher, dados, tem_exe) = (self.launcher, self.dados(), self.atual().exe.is_some());
        registrar(&format!("instalar: {}, reparar={reparar}", launcher.nome()));
        let (tx, prog) = self.comecar();
        std::thread::spawn(move || {
            let r = protegido(|| {
                let rede = Rede::nova()?;
                if !tem_exe {
                    sistema::garantir_launcher(&rede, launcher, &prog)?;
                }
                let fonte = match (&arquivo, &versao) {
                    (Some(a), _) => Fonte::Arquivo(a),
                    (None, Some(v)) => Fonte::Publicada(v),
                    _ => return Ok(String::new()),
                };
                Trabalho {
                    rede: &rede,
                    launcher,
                    dados: &dados,
                    local: &sistema::pasta("LOCALAPPDATA"),
                    ram_mb: sistema::ram_mb(),
                    reparar,
                    prog: &prog,
                    livre: &sistema::livre,
                    api_java: java::API,
                    maven: MAVEN,
                }
                .executar(fonte)
            });
            let _ = tx.send(Aviso::Pacote(r));
        });
    }

    pub fn atualizar_app(&mut self) {
        let Some(Ok(Publicado { app: Some(v), .. })) = self.consulta.clone() else { return };
        let (tx, prog) = self.comecar();
        std::thread::spawn(move || {
            let r = protegido(|| {
                let novo = sistema::pasta_do_app().join("app-novo.exe");
                prog.etapa("Atualizando o app…", v.tamanho);
                consulta().0?.baixar(&v.url, &novo, v.hash.as_ref(), &prog)?;
                sistema::trocar_app(&novo)
            });
            let _ = tx.send(Aviso::App(r));
        });
    }

    /// Recolhe o que os trabalhos mandaram. Devolve o que a janela precisa reagir.
    pub fn recolher(&mut self) -> Option<Aviso> {
        if self.trabalhando {
            self.medir();
        }
        for i in 0..self.avisos.len() {
            let aviso = match self.avisos[i].try_recv() {
                Ok(a) => a,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => {
                    self.avisos.remove(i);
                    return None;
                }
            };
            self.avisos.remove(i);
            match &aviso {
                Aviso::Consulta(r, velho) => {
                    if let Err(e) = r {
                        registrar(&format!("consulta: {e}"));
                    }
                    self.consulta = Some(r.clone());
                    self.app_velho = *velho;
                }
                Aviso::Pacote(r) => {
                    registrar(&format!("fim: {r:?}"));
                    self.trabalhando = false;
                    self.olhar_pc();
                    if r.is_ok() {
                        self.arquivo = None;
                    }
                }
                Aviso::App(r) => {
                    registrar(&format!("app: {:?}", r.as_ref().map(|_| "trocado")));
                    self.trabalhando = false;
                }
            }
            return Some(aviso);
        }
        None
    }

    fn medir(&mut self) {
        let etapa = self.prog.texto.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let feito = self.prog.feito.load(Relaxed);
        if etapa != self.etapa {
            registrar(&etapa);
            // O launcher pode ter acabado de ser instalado.
            self.olhar_pc();
            self.etapa = etapa;
            self.medida = (Instant::now(), feito);
            self.velocidade = 0.0;
        }
        let dt = self.medida.0.elapsed().as_secs_f64();
        if dt > 0.5 {
            let agora = feito.saturating_sub(self.medida.1) as f64 / dt;
            self.velocidade = if self.velocidade == 0.0 { agora } else { self.velocidade * 0.7 + agora * 0.3 };
            self.medida = (Instant::now(), feito);
        }
    }

    pub fn etapa(&self) -> &str {
        &self.etapa
    }

    pub fn cancelar(&self) {
        self.prog.cancelar.store(true, Relaxed);
    }

    /// Fração feita da etapa, ou `None` se a duração é desconhecida.
    pub fn fracao(&self) -> Option<f32> {
        let (f, t) = (self.prog.feito.load(Relaxed), self.prog.total.load(Relaxed));
        (t > 0).then(|| (f as f64 / t as f64).min(1.0) as f32)
    }

    /// "120 de 828 MB · 8,4 MB/s · falta 1 min"
    pub fn detalhe(&self) -> String {
        let (f, t) = (self.prog.feito.load(Relaxed), self.prog.total.load(Relaxed));
        if t < 1_000_000 {
            return String::new();
        }
        let mut s = format!("{} de {} MB", f / 1_000_000, t / 1_000_000);
        if self.velocidade > 1000.0 {
            s += &format!(" · {:.1} MB/s", self.velocidade / 1e6).replace('.', ",");
            let falta = (t.saturating_sub(f) as f64 / self.velocidade) as u64;
            s += &match falta {
                0..=4 => String::new(),
                5..=59 => format!(" · faltam {falta} s"),
                _ => format!(" · faltam {} min", falta.div_ceil(60)),
            };
        }
        s
    }
}

pub fn foi_cancelado(e: &str) -> bool {
    e == CANCELADO
}

pub fn e_mrpack(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mrpack")) && p.is_file()
}
