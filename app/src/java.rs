//! Java 21: usa o que já existe ou baixa o Temurin (uns 45 MB).

use crate::rede::{Hash, Rede};
use crate::{erro_arquivo, pacote, Progresso, Res};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

pub const API: &str = "https://api.adoptium.net/v3/assets/latest/21/hotspot\
?architecture=x64&image_type=jre&os=windows&vendor=eclipse";

/// Procura `bin/javaw.exe` de um Java 21 em `raiz` ou numa subpasta direta.
fn procurar(raiz: &Path) -> Option<PathBuf> {
    let filhas = fs::read_dir(raiz).into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(raiz.to_path_buf()).chain(filhas).find_map(|d| {
        let versao = fs::read_to_string(d.join("release")).ok()?;
        let exe = d.join("bin").join("javaw.exe");
        (versao.contains("JAVA_VERSION=\"21") && exe.is_file()).then_some(exe)
    })
}

/// `local` é o %LOCALAPPDATA%. O instalador antigo deixava o GraalVM 21 em `GraalVM`.
pub fn garantir(rede: &Rede, api: &str, local: &Path, prog: &Progresso) -> Res<PathBuf> {
    let nossa = local.join("ModpackMadness").join("java-21");
    if let Some(j) = procurar(&local.join("GraalVM")).or_else(|| procurar(&nossa)) {
        return Ok(j);
    }
    prog.etapa("Procurando o Java 21…", 0);
    let info = rede.json(api)?;
    let p = &info[0]["binary"]["package"];
    let (Some(url), Some(hash)) = (p["link"].as_str(), p["checksum"].as_str()) else {
        return Err("O site do Java não respondeu como esperado.".into());
    };
    prog.etapa("Baixando o Java 21…", p["size"].as_u64().unwrap_or(0));
    let arquivo = nossa.with_extension("zip");
    rede.baixar(url, &arquivo, Some(&Hash::Sha256(hash.into())), prog)?;

    // Extrai numa pasta provisória, para um Java pela metade nunca ser usado.
    let meio = nossa.with_extension("tmp");
    let _ = fs::remove_dir_all(&meio);
    extrair(&arquivo, &meio, prog)?;
    let _ = fs::remove_dir_all(&nossa);
    crate::teimar(|| fs::rename(&meio, &nossa)).map_err(|e| erro_arquivo("gravar", &nossa, e))?;
    let _ = fs::remove_file(&arquivo);
    procurar(&nossa).ok_or_else(|| "O Java baixado veio incompleto.".into())
}

fn extrair(arquivo: &Path, destino: &Path, prog: &Progresso) -> Res<()> {
    let mut zip = pacote::abrir_zip(arquivo)?;
    prog.etapa("Instalando o Java 21…", zip.len() as u64);
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).map_err(|e| format!("Java corrompido ({e})"))?;
        prog.feito.fetch_add(1, Relaxed);
        if e.is_dir() {
            continue;
        }
        let saida = destino.join(pacote::caminho_seguro(e.name())?);
        if let Some(pai) = saida.parent() {
            fs::create_dir_all(pai).map_err(|x| erro_arquivo("criar", pai, x))?;
        }
        let mut f = File::create(&saida).map_err(|x| erro_arquivo("gravar", &saida, x))?;
        std::io::copy(&mut e, &mut f).map_err(|x| erro_arquivo("gravar", &saida, x))?;
    }
    Ok(())
}
