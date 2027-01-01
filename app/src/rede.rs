use crate::{erro_arquivo, teimar, Progresso, Res, CANCELADO};
use serde_json::Value;
use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;


pub struct Rede {
    agente: ureq::Agent,
    so_https: bool,
    tentativas: u64,
    /// Base da espera entre tentativas, em ms.
    espera: u64,
}

/// Hash esperado de um download, em hexadecimal.
#[derive(Clone, Debug, PartialEq)]
pub enum Hash {
    Sha256(String),
    Sha512(String),
}

impl Rede {
    pub fn nova() -> Res<Rede> {
        Self::criar(true)
    }

    /// Aceita http simples. Só para os testes, que usam um servidor local.
    pub fn para_teste() -> Res<Rede> {
        Self::criar(false)
    }

    fn criar(so_https: bool) -> Res<Rede> {
        let tls = native_tls::TlsConnector::new().map_err(|e| format!("Falha ao iniciar o TLS: {e}"))?;
        let agente = ureq::AgentBuilder::new()
            .tls_connector(Arc::new(tls))
            .https_only(so_https)
            .try_proxy_from_env(so_https)
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(30))
            .user_agent(concat!("modpack-madness/", env!("CARGO_PKG_VERSION")))
            .build();
        Ok(Rede { agente, so_https, tentativas: 5, espera: if so_https { 500 } else { 5 } })
    }

    /// Para consultas em que é melhor desistir logo do que deixar o jogador esperando.
    pub fn impaciente(mut self) -> Rede {
        self.tentativas = 2;
        self
    }

    fn abrir(&self, url: &str, pular: u64) -> Result<ureq::Response, (String, bool)> {
        if self.so_https && !url.starts_with("https://") {
            return Err((format!("Link sem https recusado: {url}"), false));
        }
        let mut pedido = self.agente.get(url);
        if pular > 0 {
            pedido = pedido.set("Range", &format!("bytes={pular}-"));
        }
        pedido.call().map_err(|e| match e {
            ureq::Error::Status(403 | 429, _) if url.contains("api.github.com") => {
                ("O GitHub limitou as consultas. Tente de novo em alguns minutos.".into(), false)
            }
            ureq::Error::Status(c, _) => (format!("O servidor respondeu {c} em {url}"), c >= 500 || c == 429),
            ureq::Error::Transport(t) => {
                let site = url.split('/').nth(2).unwrap_or(url);
                (format!("Sem conexão com {site} ({}).", t.kind()), true)
            }
        })
    }

    fn insistir<T>(&self, f: impl Fn() -> Result<T, (String, bool)>) -> Res<T> {
        let mut n = 1;
        loop {
            match f() {
                Ok(v) => return Ok(v),
                Err((_, true)) if n < self.tentativas => {
                    std::thread::sleep(Duration::from_millis(self.espera * n * n));
                    n += 1;
                }
                Err((e, _)) => return Err(e),
            }
        }
    }

    pub fn texto(&self, url: &str) -> Res<String> {
        self.insistir(|| {
            self.abrir(url, 0)?.into_string().map_err(|e| (format!("Resposta cortada de {url} ({e})"), true))
        })
    }

    pub fn json(&self, url: &str) -> Res<Value> {
        serde_json::from_str(&self.texto(url)?).map_err(|e| format!("Resposta inválida de {url} ({e})"))
    }

    /// Baixa para `destino`, conferindo o hash. O arquivo só aparece com o nome
    /// final depois de completo; se já existir e estiver certo, não baixa de novo.
    /// Se a conexão cair, continua de onde parou, até em outra execução.
    pub fn baixar(&self, url: &str, destino: &Path, hash: Option<&Hash>, prog: &Progresso) -> Res<()> {
        if let Some(h) = hash {
            if confere(destino, h) {
                prog.feito.fetch_add(tamanho_de(destino), Relaxed);
                return Ok(());
            }
        }
        if let Some(pai) = destino.parent() {
            fs::create_dir_all(pai).map_err(|e| erro_arquivo("criar", pai, e))?;
        }
        let parcial = destino.with_extension("parcial");
        if hash.is_none() {
            // Sem hash não dá para saber se o pedaço antigo é do mesmo arquivo.
            let _ = fs::remove_file(&parcial);
        }
        let mut contado = 0;
        let contado = std::cell::RefCell::new(&mut contado);
        self.insistir(|| {
            let c = &mut **contado.borrow_mut();
            prog.feito.fetch_sub(std::mem::take(c), Relaxed);
            self.tentar(url, &parcial, hash, prog, c)
        })?;
        teimar(|| fs::rename(&parcial, destino)).map_err(|e| erro_arquivo("gravar", destino, e))
    }

    fn tentar(
        &self,
        url: &str,
        parcial: &Path,
        hash: Option<&Hash>,
        prog: &Progresso,
        contado: &mut u64,
    ) -> Result<(), (String, bool)> {
        let gravar = |e| (erro_arquivo("gravar", parcial, e), false);
        prog.conferir_cancelamento().map_err(|e| (e, false))?;
        let ja = tamanho_de(parcial);
        if ja > 0 && hash.is_some_and(|h| confere(parcial, h)) {
            *contado = ja;
            prog.feito.fetch_add(ja, Relaxed);
            return Ok(());
        }
        let resposta = self.abrir(url, ja).inspect_err(|_| {
            // O pedaço guardado pode ser o motivo da recusa; a próxima começa do zero.
            if ja > 0 {
                let _ = fs::remove_file(parcial);
            }
        });
        let resposta = resposta.map_err(|(e, de_novo)| (e, de_novo || ja > 0))?;
        let continua = resposta.status() == 206;
        let falta: Option<u64> = resposta.header("content-length").and_then(|v| v.parse().ok());
        let mut saida = OpenOptions::new()
            .create(true)
            .write(true)
            .append(continua)
            .truncate(!continua)
            .open(parcial)
            .map_err(gravar)?;
        let inicio = if continua { ja } else { 0 };
        *contado = inicio;
        prog.feito.fetch_add(inicio, Relaxed);
        let mut entrada = resposta.into_reader();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if prog.cancelar.load(Relaxed) {
                return Err((CANCELADO.into(), false));
            }
            let n = entrada.read(&mut buf).map_err(|e| (format!("Download interrompido: {url} ({e})"), true))?;
            if n == 0 {
                break;
            }
            saida.write_all(&buf[..n]).map_err(gravar)?;
            *contado += n as u64;
            prog.feito.fetch_add(n as u64, Relaxed);
        }
        drop(saida);
        if falta.is_some_and(|t| t != *contado - inicio) {
            return Err((format!("Download incompleto: {url}"), true));
        }
        if hash.is_some_and(|h| !confere(parcial, h)) {
            let _ = fs::remove_file(parcial);
            return Err((format!("Arquivo corrompido no download: {url}"), true));
        }
        Ok(())
    }
}

fn tamanho_de(caminho: &Path) -> u64 {
    fs::metadata(caminho).map_or(0, |m| m.len())
}

fn hash_de<D: Digest>(caminho: &Path) -> Option<String> {
    let mut f = File::open(caminho).ok()?;
    let mut d = D::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match f.read(&mut buf).ok()? {
            0 => break,
            n => d.update(&buf[..n]),
        }
    }
    Some(hex(&d.finalize()))
}

pub fn sha256_arquivo(caminho: &Path) -> Option<String> {
    hash_de::<Sha256>(caminho)
}

pub fn sha512_arquivo(caminho: &Path) -> Option<String> {
    hash_de::<Sha512>(caminho)
}

pub fn sha512_bytes(b: &[u8]) -> String {
    hex(&Sha512::digest(b))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn confere(caminho: &Path, h: &Hash) -> bool {
    let (achado, certo) = match h {
        Hash::Sha256(s) => (hash_de::<Sha256>(caminho), s),
        Hash::Sha512(s) => (hash_de::<Sha512>(caminho), s),
    };
    achado.is_some_and(|a| a.eq_ignore_ascii_case(certo))
}
