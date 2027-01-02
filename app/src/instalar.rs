//! Aplica um pacote na pasta do jogo mexendo só no que mudou.

use crate::pacote::{caminho_seguro, ler_entrada, Origem, Pacote, Zip};
use crate::rede::{sha512_arquivo, Hash, Rede};
use crate::{erro_arquivo, teimar, Progresso, Res};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

const MANIFESTO: &str = ".madness.json";
const TEMPORARIA: &str = ".madness-tmp";
const DOWNLOADS_JUNTOS: usize = 6;

/// O que o app instalou: caminho relativo -> sha512.
#[derive(Default, Debug, Clone)]
pub struct Manifesto {
    /// Vazia quando uma instalação parou no meio.
    pub versao: String,
    pub arquivos: BTreeMap<String, String>,
    /// Memória que o app configurou, em MB. Se ainda for a mesma, o jogador não a mudou.
    pub memoria: Option<u64>,
}

impl Manifesto {
    pub fn ler(jogo: &Path) -> Option<Manifesto> {
        let v: Value = serde_json::from_slice(&fs::read(jogo.join(MANIFESTO)).ok()?).ok()?;
        let arquivos = v["arquivos"].as_object()?.iter();
        Some(Manifesto {
            versao: v["versao"].as_str()?.into(),
            arquivos: arquivos
                .filter(|(c, _)| caminho_seguro(c).is_ok())
                .filter_map(|(c, h)| Some((c.clone(), h.as_str()?.to_string())))
                .collect(),
            memoria: v["memoria"].as_u64(),
        })
    }

    pub fn gravar(&self, jogo: &Path) -> Res<()> {
        let v = json!({"versao": self.versao, "arquivos": self.arquivos, "memoria": self.memoria});
        gravar_arquivo(&jogo.join(MANIFESTO), v.to_string().as_bytes())
    }
}

/// Grava num arquivo ao lado e troca no fim, para nunca deixar pela metade.
pub fn gravar_arquivo(caminho: &Path, dados: &[u8]) -> Res<()> {
    if let Some(pai) = caminho.parent() {
        fs::create_dir_all(pai).map_err(|e| erro_arquivo("criar", pai, e))?;
    }
    let mut nome = caminho.file_name().unwrap_or_default().to_os_string();
    nome.push(".novo");
    let novo = caminho.with_file_name(nome);
    fs::write(&novo, dados).map_err(|e| erro_arquivo("gravar", &novo, e))?;
    teimar(|| fs::rename(&novo, caminho)).map_err(|e| erro_arquivo("gravar", caminho, e))
}

fn desativado(caminho: &Path) -> PathBuf {
    let mut s = caminho.as_os_str().to_os_string();
    s.push(".disabled");
    s.into()
}

fn apagar(caminho: &Path) -> Res<()> {
    match teimar(|| fs::remove_file(caminho)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(erro_arquivo("apagar", caminho, e)),
        _ => Ok(()),
    }
}

/// Decide se um arquivo do pacote precisa ser gravado.
fn precisa(jogo: &Path, caminho: &str, origem: &Origem, antes: &Manifesto, reparar: bool) -> bool {
    let local = jogo.join(caminho);
    let e_mod = caminho.starts_with("mods/");
    let Ok(meta) = fs::metadata(&local) else {
        // Mod que o jogador desativou no launcher continua desativado.
        return reparar || !(e_mod && desativado(&local).exists());
    };
    // Teclas e vídeo são do jogador.
    if caminho == "options.txt" {
        return false;
    }
    let instalado = antes.arquivos.get(caminho).map(String::as_str);
    let completo = !reparar && !antes.versao.is_empty();
    if completo && instalado == Some(origem.sha512()) {
        // O pacote não mudou este arquivo. Config editada pelo jogador fica como está.
        if !e_mod || meta.len() == origem.tamanho() {
            return false;
        }
    }
    sha512_arquivo(&local).as_deref() != Some(origem.sha512())
}

/// Estimativa de quanto falta baixar, olhando só se os arquivos existem.
pub fn falta_baixar(pacote: &Pacote, jogo: &Path) -> u64 {
    pacote.arquivos.iter().filter(|(c, _)| !jogo.join(c).exists()).map(|(_, o)| o.tamanho()).sum()
}

/// O Java abre os mods sem deixar apagar. Descobrir antes evita parar no meio.
fn em_uso(caminho: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        let r = fs::OpenOptions::new().access_mode(DELETE).share_mode(7).open(caminho);
        matches!(r, Err(e) if e.raw_os_error() == Some(32))
    }
    #[cfg(not(windows))]
    {
        let _ = caminho;
        false
    }
}

pub fn aplicar(
    rede: &Rede,
    zip: &mut Zip,
    pacote: &Pacote,
    versao: &str,
    jogo: &Path,
    reparar: bool,
    prog: &Progresso,
) -> Res<()> {
    fs::create_dir_all(jogo).map_err(|e| erro_arquivo("criar", jogo, e))?;
    let antes = Manifesto::ler(jogo).unwrap_or_default();
    prog.etapa("Conferindo arquivos…", 0);
    let mudar: Vec<(&String, &Origem)> =
        pacote.arquivos.iter().filter(|(c, o)| precisa(jogo, c, o, &antes, reparar)).collect();

    let saem: Vec<&String> =
        antes.arquivos.keys().filter(|c| !pacote.arquivos.contains_key(*c) && *c != "options.txt").collect();
    if saem.iter().copied().chain(mudar.iter().map(|m| m.0)).any(|c| em_uso(&jogo.join(c))) {
        return Err("O Minecraft está aberto. Feche o jogo e tente de novo.".into());
    }

    // 1. Baixa tudo para uma pasta à parte. Até aqui o jogo não foi tocado.
    let tmp = jogo.join(TEMPORARIA);
    baixar_todos(rede, &mudar, &tmp, prog)?;

    prog.conferir_cancelamento()?;

    // 2. Marca como incompleto, para a próxima execução conferir tudo se esta parar.
    prog.etapa("Aplicando a atualização…", 0);
    let mut meio = Manifesto { versao: String::new(), arquivos: antes.arquivos.clone(), memoria: antes.memoria };
    for (c, o) in &pacote.arquivos {
        meio.arquivos.entry(c.clone()).or_insert_with(|| o.sha512().into());
    }
    meio.gravar(jogo)?;

    // 3. Tira o que saiu do pacote e coloca o que mudou.
    for c in saem {
        let local = jogo.join(c);
        apagar(&local)?;
        apagar(&desativado(&local))?;
    }
    for (c, o) in &mudar {
        let local = jogo.join(c);
        match o {
            Origem::Dentro { entrada, .. } => gravar_arquivo(&local, &ler_entrada(zip, entrada)?)?,
            Origem::Link(b) => {
                if let Some(pai) = local.parent() {
                    fs::create_dir_all(pai).map_err(|e| erro_arquivo("criar", pai, e))?;
                }
                // Move para não gastar o dobro do disco. Só copia se outro caminho usar o mesmo conteúdo.
                let baixado = tmp.join(&b.sha512);
                let usos = mudar.iter().filter(|(_, x)| matches!(x, Origem::Link(l) if l.sha512 == b.sha512)).count();
                teimar(|| if usos > 1 { fs::copy(&baixado, &local).map(|_| ()) } else { fs::rename(&baixado, &local) })
                    .map_err(|e| erro_arquivo("gravar", &local, e))?;
            }
        }
        if c.starts_with("mods/") {
            apagar(&desativado(&local))?;
        }
    }
    if reparar {
        afastar_mods_de_fora(jogo, pacote)?;
    }

    Manifesto {
        versao: versao.into(),
        arquivos: pacote.arquivos.iter().map(|(c, o)| (c.clone(), o.sha512().into())).collect(),
        memoria: antes.memoria,
    }
    .gravar(jogo)?;
    let _ = fs::remove_dir_all(&tmp);
    Ok(())
}

/// No reparo, mods que não são do pacote são desativados, sem apagar.
fn afastar_mods_de_fora(jogo: &Path, pacote: &Pacote) -> Res<()> {
    for e in fs::read_dir(jogo.join("mods")).into_iter().flatten().flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        if nome.ends_with(".jar") && !pacote.arquivos.contains_key(&format!("mods/{nome}")) {
            teimar(|| fs::rename(e.path(), desativado(&e.path()))).map_err(|x| erro_arquivo("desativar", &e.path(), x))?;
        }
    }
    Ok(())
}

fn baixar_todos(rede: &Rede, mudar: &[(&String, &Origem)], tmp: &Path, prog: &Progresso) -> Res<()> {
    let mut links = BTreeMap::new();
    for (c, o) in mudar {
        if let Origem::Link(b) = o {
            if b.sha512.len() != 128 || !b.sha512.bytes().all(|x| x.is_ascii_hexdigit()) {
                return Err(format!("{c} tem um sha512 inválido."));
            }
            links.insert(&b.sha512, b);
        }
    }
    let fila: Vec<_> = links.into_values().collect();
    if fila.is_empty() {
        return Ok(());
    }
    let total = fila.iter().map(|b| b.tamanho).sum();
    prog.etapa(&format!("Baixando {} arquivos…", fila.len()), total);
    let (proximo, parar, erro) = (AtomicUsize::new(0), AtomicBool::new(false), Mutex::new(None));
    std::thread::scope(|s| {
        for _ in 0..DOWNLOADS_JUNTOS.min(fila.len()) {
            s.spawn(|| {
                while !parar.load(Relaxed) {
                    let Some(b) = fila.get(proximo.fetch_add(1, Relaxed)) else { break };
                    let destino = tmp.join(&b.sha512);
                    let hash = Hash::Sha512(b.sha512.clone());
                    let mut ultimo = Ok(());
                    for url in &b.urls {
                        ultimo = rede.baixar(url, &destino, Some(&hash), prog);
                        if ultimo.is_ok() || prog.cancelar.load(Relaxed) {
                            break;
                        }
                    }
                    if let Err(e) = ultimo {
                        parar.store(true, Relaxed);
                        erro.lock().unwrap().get_or_insert(e);
                    }
                }
            });
        }
    });
    erro.into_inner().unwrap().map_or(Ok(()), Err)
}
