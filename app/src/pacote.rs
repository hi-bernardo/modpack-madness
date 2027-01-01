//! Descobre a versão publicada no GitHub e lê o `.mrpack`.

use crate::rede::{sha512_bytes, Hash, Rede};
use crate::{erro_arquivo, Res};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const API: &str = "https://api.github.com/repos/hi-bernardo/modpack-madness/releases?per_page=30";

#[derive(Clone, Debug, PartialEq)]
pub struct Versao {
    pub tag: String,
    pub url: String,
    pub hash: Option<Hash>,
    pub tamanho: u64,
}

/// O que há publicado: o modpack e o próprio app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Publicado {
    /// `None` enquanto só houver o pack antigo.
    pub pacote: Option<Versao>,
    pub app: Option<Versao>,
}

pub fn consultar(rede: &Rede, api: &str) -> Res<Publicado> {
    let lista = rede.json(api)?;
    Ok(Publicado { pacote: escolher(&lista), app: escolher_app(&lista) })
}

/// O `.exe` fica sempre na release `app`; o hash dele diz se este aqui está velho.
fn escolher_app(releases: &Value) -> Option<Versao> {
    let r = releases.as_array()?.iter().find(|r| r["tag_name"] == "app")?;
    versao_de(r, |n| n == "ModpackMadness.exe")
}

/// Monta a versão a partir do anexo de uma release cujo nome satisfaz `serve`.
pub fn versao_de(release: &Value, serve: impl Fn(&str) -> bool) -> Option<Versao> {
    let a = release["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(&serve))?;
    Some(Versao {
        tag: release["tag_name"].as_str()?.into(),
        url: a["browser_download_url"].as_str()?.into(),
        hash: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| Hash::Sha256(h.into())),
        tamanho: a["size"].as_u64().unwrap_or(0),
    })
}

fn escolher(releases: &Value) -> Option<Versao> {
    releases.as_array()?.iter().find_map(|r| {
        let tag = r["tag_name"].as_str()?;
        // As v1.x são o pack antigo, em Fabric 1.20.1.
        if r["draft"] == true || r["prerelease"] == true || tag.starts_with("v1.") {
            return None;
        }
        versao_de(r, |n| n.ends_with(".mrpack"))
    })
}

#[derive(Debug)]
pub struct Baixavel {
    pub urls: Vec<String>,
    pub sha512: String,
    pub tamanho: u64,
}

#[derive(Debug)]
pub enum Origem {
    Link(Baixavel),
    /// Conteúdo que veio dentro do próprio pacote.
    Dentro { entrada: String, sha512: String, tamanho: u64 },
}

impl Origem {
    pub fn sha512(&self) -> &str {
        match self {
            Origem::Link(b) => &b.sha512,
            Origem::Dentro { sha512, .. } => sha512,
        }
    }
    pub fn tamanho(&self) -> u64 {
        match self {
            Origem::Link(b) => b.tamanho,
            Origem::Dentro { tamanho, .. } => *tamanho,
        }
    }
}

#[derive(Debug)]
pub struct Pacote {
    pub versao: String,
    pub minecraft: String,
    pub neoforge: String,
    pub arquivos: BTreeMap<String, Origem>,
    pub java_args: String,
    /// Memória em MB para PCs com até 8 GB, até 16 GB e acima disso.
    pub memoria: [u64; 3],
}

const JAVA_ARGS: &str = "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:MaxGCPauseMillis=100 \
-XX:+DisableExplicitGC -XX:+ParallelRefProcEnabled -XX:G1NewSizePercent=20 -XX:G1ReservePercent=15 \
-XX:G1HeapRegionSize=16M -XX:+PerfDisableSharedMem -XX:+UseStringDeduplication";

pub type Zip = zip::ZipArchive<File>;

pub fn abrir_zip(caminho: &Path) -> Res<Zip> {
    let f = File::open(caminho).map_err(|e| erro_arquivo("abrir", caminho, e))?;
    zip::ZipArchive::new(f).map_err(|e| format!("Arquivo compactado inválido: {} ({e})", caminho.display()))
}

pub fn ler_entrada(zip: &mut Zip, nome: &str) -> Res<Vec<u8>> {
    let mut e = zip.by_name(nome).map_err(|e| format!("Falta {nome} no pacote ({e})"))?;
    let mut v = Vec::new();
    e.read_to_end(&mut v).map_err(|e| format!("Pacote corrompido em {nome} ({e})"))?;
    Ok(v)
}

pub fn ler(zip: &mut Zip) -> Res<Pacote> {
    let indice: Value = serde_json::from_slice(&ler_entrada(zip, "modrinth.index.json")?)
        .map_err(|e| format!("Índice do pacote inválido ({e})"))?;
    let dep = |n: &str| indice["dependencies"][n].as_str().map(str::to_string);
    let minecraft = dep("minecraft").ok_or("O pacote não diz a versão do Minecraft.")?;
    let neoforge = dep("neoforge").ok_or("Este pacote não é de NeoForge.")?;
    for v in [&minecraft, &neoforge] {
        if !v.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) {
            return Err(format!("Versão inválida no pacote: {v}"));
        }
    }

    let mut arquivos = BTreeMap::new();
    for f in indice["files"].as_array().ok_or("O pacote não tem lista de arquivos.")? {
        if f["env"]["client"] == "unsupported" {
            continue;
        }
        let caminho = caminho_seguro(f["path"].as_str().unwrap_or(""))?;
        let sha512 = f["hashes"]["sha512"].as_str().ok_or(format!("{caminho} está sem sha512."))?;
        let urls: Vec<String> =
            f["downloads"].as_array().into_iter().flatten().filter_map(|u| u.as_str().map(Into::into)).collect();
        if urls.is_empty() {
            return Err(format!("{caminho} está sem link de download."));
        }
        let b = Baixavel { urls, sha512: sha512.to_lowercase(), tamanho: f["fileSize"].as_u64().unwrap_or(0) };
        arquivos.insert(caminho, Origem::Link(b));
    }

    // client-overrides vem depois porque tem prioridade sobre overrides.
    let nomes: Vec<String> = zip.file_names().map(str::to_string).collect();
    for prefixo in ["overrides/", "client-overrides/"] {
        for nome in nomes.iter().filter(|n| !n.ends_with('/')) {
            let Some(resto) = nome.strip_prefix(prefixo) else { continue };
            let caminho = caminho_seguro(resto)?;
            let dados = ler_entrada(zip, nome)?;
            let o = Origem::Dentro {
                entrada: nome.clone(),
                sha512: sha512_bytes(&dados),
                tamanho: dados.len() as u64,
            };
            arquivos.insert(caminho, o);
        }
    }

    let extra: Value = if nomes.iter().any(|n| n == "madness.json") {
        serde_json::from_slice(&ler_entrada(zip, "madness.json")?).map_err(|e| format!("madness.json inválido ({e})"))?
    } else {
        Value::Null
    };
    let mem = |n: &str, padrao| extra["memoria_mb"][n].as_u64().unwrap_or(padrao);
    Ok(Pacote {
        versao: indice["versionId"].as_str().unwrap_or("?").into(),
        minecraft,
        neoforge,
        arquivos,
        java_args: extra["java_args"].as_str().unwrap_or(JAVA_ARGS).replace(['\r', '\n'], " "),
        memoria: [mem("ate_8gb", 4096), mem("ate_16gb", 6144), mem("acima", 8192)],
    })
}

/// Impede que um pacote grave fora da pasta do jogo.
pub fn caminho_seguro(c: &str) -> Res<String> {
    let ruim = |p: &str| {
        p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']) || p.contains(['\\', ':', '\0'])
    };
    if c.split('/').any(ruim) {
        return Err(format!("Caminho inválido no pacote: {c:?}"));
    }
    Ok(c.into())
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn caminhos() {
        assert!(caminho_seguro("mods/a b.jar").is_ok());
        for c in ["", "/etc/x", "../x", "mods/../../x", "C:/x", "mods\\x", "a//b", "mods/", "mods/x."] {
            assert!(caminho_seguro(c).is_err(), "{c}");
        }
    }

    #[test]
    fn escolhe_a_release_certa() {
        let r = |tag: &str, pre: bool, nome: &str| {
            json!({"tag_name": tag, "draft": false, "prerelease": pre,
                   "assets": [{"name": nome, "browser_download_url": "https://x", "size": 5, "digest": "sha256:ab"}]})
        };
        let lista = json!([
            r("app", false, "ModpackMadness.exe"),
            r("v2.1", true, "Modpack-Madness.mrpack"),
            r("v2.0", false, "Modpack-Madness.mrpack"),
            r("v1.3", false, "Modpack-Madness.mrpack")
        ]);
        let v = escolher(&lista).unwrap();
        assert_eq!((v.tag.as_str(), v.hash), ("v2.0", Some(Hash::Sha256("ab".into()))));
        assert_eq!(escolher_app(&lista).unwrap().tag, "app");
        assert_eq!(escolher(&json!([r("v1.3", false, "Modpack-Madness.mrpack")])), None);
    }
}
