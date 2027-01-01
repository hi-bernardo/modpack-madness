use crate::{erro_arquivo, Res};
use serde_json::Value;
use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

const TENTATIVAS: u64 = 4;

pub struct Rede {
    agente: ureq::Agent,
    so_https: bool,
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
        Ok(Rede { agente, so_https })
    }

    fn abrir(&self, url: &str) -> Result<ureq::Response, (String, bool)> {
        if self.so_https && !url.starts_with("https://") {
            return Err((format!("Link sem https recusado: {url}"), false));
        }
        self.agente.get(url).call().map_err(|e| match e {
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
                Err((_, true)) if n < TENTATIVAS => {
                    std::thread::sleep(Duration::from_millis(500 * n * n));
                    n += 1;
                }
                Err((e, _)) => return Err(e),
            }
        }
    }

    pub fn texto(&self, url: &str) -> Res<String> {
        self.insistir(|| {
            self.abrir(url)?.into_string().map_err(|e| (format!("Resposta cortada de {url} ({e})"), true))
        })
    }

    pub fn json(&self, url: &str) -> Res<Value> {
        serde_json::from_str(&self.texto(url)?).map_err(|e| format!("Resposta inválida de {url} ({e})"))
    }

    /// Baixa para `destino`, conferindo o hash. O arquivo só aparece com o nome
    /// final depois de completo; se já existir e estiver certo, não baixa de novo.
    pub fn baixar(&self, url: &str, destino: &Path, hash: Option<&Hash>, feito: &AtomicU64) -> Res<()> {
        if let Some(h) = hash {
            if confere(destino, h) {
                feito.fetch_add(fs::metadata(destino).map_or(0, |m| m.len()), Relaxed);
                return Ok(());
            }
        }
        if let Some(pai) = destino.parent() {
            fs::create_dir_all(pai).map_err(|e| erro_arquivo("criar", pai, e))?;
        }
        let parcial = destino.with_extension("parcial");
        self.insistir(|| {
            let mut contado = 0;
            self.tentar(url, &parcial, hash, feito, &mut contado).inspect_err(|_| {
                feito.fetch_sub(contado, Relaxed);
                let _ = fs::remove_file(&parcial);
            })
        })?;
        fs::rename(&parcial, destino).map_err(|e| erro_arquivo("gravar", destino, e))
    }

    fn tentar(
        &self,
        url: &str,
        parcial: &Path,
        hash: Option<&Hash>,
        feito: &AtomicU64,
        contado: &mut u64,
    ) -> Result<(), (String, bool)> {
        let resposta = self.abrir(url)?;
        let tamanho: Option<u64> = resposta.header("content-length").and_then(|v| v.parse().ok());
        let mut entrada = resposta.into_reader();
        let mut saida = File::create(parcial).map_err(|e| (erro_arquivo("gravar", parcial, e), false))?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = entrada.read(&mut buf).map_err(|e| (format!("Download interrompido: {url} ({e})"), true))?;
            if n == 0 {
                break;
            }
            saida.write_all(&buf[..n]).map_err(|e| (erro_arquivo("gravar", parcial, e), false))?;
            *contado += n as u64;
            feito.fetch_add(n as u64, Relaxed);
        }
        drop(saida);
        if tamanho.is_some_and(|t| t != *contado) {
            return Err((format!("Download incompleto: {url}"), true));
        }
        match hash {
            Some(h) if !confere(parcial, h) => Err((format!("Arquivo corrompido no download: {url}"), true)),
            _ => Ok(()),
        }
    }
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
