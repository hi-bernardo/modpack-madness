//! Cria a instância no Prism Launcher e o perfil no SKLauncher.

use crate::instalar::{self, gravar_arquivo, Manifesto};
use crate::pacote::{self, Pacote, Versao};
use crate::rede::{Hash, Rede};
use crate::{erro_arquivo, java, Progresso, Res};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";
/// Nome da pasta da instância. Diferente do pack antigo, que não é tocado.
pub const INSTANCIA: &str = "ModpackMadness-NeoForge";
const NOME: &str = "Modpack Madness";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launcher {
    Prism,
    Sk,
}

impl Launcher {
    pub fn nome(self) -> &'static str {
        match self {
            Launcher::Prism => "Prism Launcher",
            Launcher::Sk => "SKLauncher",
        }
    }

    /// Pasta da instância. `dados` é a pasta do Prism ou a `.minecraft` do SKLauncher.
    fn instancia(self, dados: &Path) -> PathBuf {
        match self {
            Launcher::Prism => pasta_instancias_prism(dados).join(INSTANCIA),
            Launcher::Sk => dados.join("instances").join(INSTANCIA),
        }
    }

    /// Pasta onde ficam mods, configs e mundos.
    pub fn jogo(self, dados: &Path) -> PathBuf {
        match self {
            Launcher::Prism => self.instancia(dados).join(".minecraft"),
            Launcher::Sk => self.instancia(dados),
        }
    }
}

/// O Prism deixa trocar a pasta de instâncias nas configurações dele.
fn pasta_instancias_prism(dados: &Path) -> PathBuf {
    let cfg = fs::read_to_string(dados.join("prismlauncher.cfg")).unwrap_or_default();
    let escolhida = cfg.lines().find_map(|l| l.strip_prefix("InstanceDir=")).map(|v| v.trim().trim_matches('"'));
    match escolhida {
        Some(v) if !v.is_empty() => dados.join(v.replace("\\\\", "/")),
        _ => dados.join("instances"),
    }
}

pub struct Trabalho<'a> {
    pub rede: &'a Rede,
    pub launcher: Launcher,
    pub dados: &'a Path,
    /// %LOCALAPPDATA%, onde fica o Java.
    pub local: &'a Path,
    pub ram_mb: u64,
    pub reparar: bool,
    pub prog: &'a Progresso,
    /// Espaço livre, em bytes, no disco de uma pasta. `None` se não der para saber.
    pub livre: &'a (dyn Fn(&Path) -> Option<u64> + Sync),
    pub api_java: &'a str,
    pub maven: &'a str,
}

pub enum Fonte<'a> {
    Publicada(&'a Versao),
    Arquivo(&'a Path),
}

impl Trabalho<'_> {
    /// Instala, atualiza ou repara. Devolve a versão que ficou instalada.
    pub fn executar(&self, fonte: Fonte) -> Res<String> {
        let temp = self.local.join("ModpackMadness");
        let baixado = temp.join("pacote.mrpack");
        let caminho = match fonte {
            Fonte::Arquivo(a) => a,
            Fonte::Publicada(v) => {
                self.prog.etapa("Baixando a lista de mods…", v.tamanho);
                self.rede.baixar(&v.url, &baixado, v.hash.as_ref(), self.prog)?;
                &baixado
            }
        };
        let mut zip = pacote::abrir_zip(caminho)?;
        let pacote = pacote::ler(&mut zip)?;
        let versao = match fonte {
            Fonte::Publicada(v) => v.tag.clone(),
            Fonte::Arquivo(_) => pacote.versao.clone(),
        };

        // O jogo inteiro, com Java, bibliotecas e recursos, passa um pouco de 1 GB além dos mods.
        let jogo = self.launcher.jogo(self.dados);
        let falta = instalar::falta_baixar(&pacote, &jogo) + 1_500_000_000;
        if let Some(livre) = (self.livre)(self.dados).filter(|l| *l < falta) {
            let gb = |b: u64| format!("{:.1}", b as f64 / 1e9).replace('.', ",");
            return Err(format!(
                "Falta espaço no disco: são necessários {} GB livres, e há {} GB.",
                gb(falta),
                gb(livre)
            ));
        }

        let javaw = java::garantir(self.rede, self.api_java, self.local, self.prog)?;
        if self.launcher == Launcher::Sk {
            self.instalar_neoforge(&pacote, &javaw, &temp)?;
        }
        let padrao = Manifesto::ler(&jogo).map(|m| {
            // A v2.0-teste não anotava a memória. Estes são os valores dela.
            m.memoria.unwrap_or(if self.ram_mb <= 8_192 { 4096 } else { 6144 })
        });
        instalar::aplicar(self.rede, &mut zip, &pacote, &versao, &jogo, self.reparar, self.prog)?;

        self.prog.etapa("Configurando o launcher…", 0);
        let mb = memoria(&pacote, self.ram_mb);
        match self.launcher {
            Launcher::Prism => self.configurar_prism(&pacote, &javaw, mb, padrao)?,
            Launcher::Sk => self.configurar_sk(&pacote, &javaw, mb, padrao)?,
        }
        if let Some(m) = Manifesto::ler(&jogo) {
            Manifesto { memoria: Some(mb), ..m }.gravar(&jogo)?;
        }
        drop(zip);
        let _ = fs::remove_file(&baixado);
        Ok(versao)
    }

    fn configurar_prism(&self, p: &Pacote, javaw: &Path, mb: u64, padrao: Option<u64>) -> Res<()> {
        let dir = self.launcher.instancia(self.dados);
        let comp = json!({"formatVersion": 1, "components": [
            {"uid": "net.minecraft", "version": p.minecraft, "important": true},
            {"uid": "net.neoforged", "version": p.neoforge},
        ]});
        // O Prism guarda dados próprios neste arquivo; só troca quando a versão muda.
        let arq = dir.join("mmc-pack.json");
        let atual = ler_json(&arq).unwrap_or(Value::Null);
        let tem = |uid: &str, v: &str| {
            atual["components"].as_array().into_iter().flatten().any(|c| c["uid"] == uid && c["version"] == v)
        };
        if !(tem("net.minecraft", &p.minecraft) && tem("net.neoforged", &p.neoforge)) {
            gravar_arquivo(&arq, format!("{comp:#}").as_bytes())?;
        }

        let cfg = dir.join("instance.cfg");
        let existente = fs::read_to_string(&cfg).ok();
        let java = javaw.to_string_lossy().replace('\\', "/");
        let mut chaves = vec![
            ("OverrideJavaLocation", "true".to_string()),
            ("AutomaticJava", "false".into()),
            ("JavaPath", java),
            ("OverrideJavaArgs", "true".into()),
            ("JvmArgs", p.java_args.clone()),
        ];
        // A memória acompanha o pacote até o jogador escolher outra.
        let atual = existente.iter().flat_map(|t| t.lines()).find_map(|l| l.strip_prefix("MaxMemAlloc=")?.parse().ok());
        if existente.is_none() || self.reparar || (padrao.is_some() && atual == padrao) {
            chaves.push(("OverrideMemory", "true".into()));
            chaves.push(("MinMemAlloc", "1024".into()));
            chaves.push(("MaxMemAlloc", mb.to_string()));
        }
        let base = existente
            .unwrap_or_else(|| format!("[General]\nConfigVersion=1.2\nInstanceType=OneSix\niconKey=default\nname={NOME}\n"));
        gravar_arquivo(&cfg, mesclar_cfg(&base, &chaves).as_bytes())
    }

    fn instalar_neoforge(&self, p: &Pacote, javaw: &Path, temp: &Path) -> Res<()> {
        let id = format!("neoforge-{}", p.neoforge);
        let pronto = self.dados.join("versions").join(&id).join(format!("{id}.json"));
        if pronto.is_file() && !self.reparar {
            return Ok(());
        }
        self.prog.etapa("Baixando o NeoForge…", 0);
        let url = format!("{}/{v}/neoforge-{v}-installer.jar", self.maven, v = p.neoforge);
        let hash = self.rede.texto(&format!("{url}.sha256"))?.trim().to_string();
        let jar = temp.join("neoforge-instalador.jar");
        self.rede.baixar(&url, &jar, Some(&Hash::Sha256(hash)), self.prog)?;

        // O instalador exige este arquivo e cria nele um perfil próprio, que não queremos.
        let perfis = self.dados.join("launcher_profiles.json");
        let antes = match fs::read(&perfis) {
            Ok(b) => b,
            Err(_) => br#"{"profiles":{},"settings":{},"version":3}"#.to_vec(),
        };
        gravar_arquivo(&perfis, &antes)?;

        self.prog.conferir_cancelamento()?;
        self.prog.etapa("Instalando o NeoForge, pode levar alguns minutos…", 0);
        let mut cmd = Command::new(javaw.with_file_name("java.exe"));
        cmd.arg("-jar").arg(&jar).arg("--installClient").arg(self.dados).current_dir(temp);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // sem janela preta
        let saida = cmd.output().map_err(|e| erro_arquivo("abrir", javaw, e));
        gravar_arquivo(&perfis, &antes)?;
        let saida = saida?;
        if !saida.status.success() || !pronto.is_file() {
            let log = temp.join("neoforge-erro.txt");
            let _ = fs::write(&log, [saida.stdout, saida.stderr].concat());
            return Err(format!("O NeoForge não instalou. Detalhes em {}", log.display()));
        }
        let _ = fs::remove_file(&jar);
        Ok(())
    }

    fn configurar_sk(&self, p: &Pacote, javaw: &Path, mb: u64, padrao: Option<u64>) -> Res<()> {
        let arq = self.dados.join("launcher_profiles.json");
        let mut raiz = match ler_json(&arq) {
            Some(v) if v.is_object() => v,
            _ => {
                // Ilegível: guarda uma cópia antes de recomeçar.
                let _ = fs::copy(&arq, arq.with_extension("json.antigo"));
                json!({"settings": {}, "version": 3})
            }
        };
        if !raiz["profiles"].is_object() {
            raiz["profiles"] = json!({});
        }
        let agora = agora_iso();
        let perfil = &mut raiz["profiles"][INSTANCIA];
        if !perfil.is_object() {
            *perfil = json!({"created": agora, "icon": "Grass", "memoryMax": mb});
        } else if self.reparar || (padrao.is_some() && perfil["memoryMax"].as_u64() == padrao) {
            perfil["memoryMax"] = mb.into();
        }
        let mb = perfil["memoryMax"].as_u64().unwrap_or(mb);
        perfil["name"] = NOME.into();
        perfil["type"] = "custom".into();
        perfil["gameDir"] = self.launcher.jogo(self.dados).to_string_lossy().into();
        perfil["lastVersionId"] = format!("neoforge-{}", p.neoforge).into();
        perfil["lastUsed"] = agora.into();
        perfil["javaDir"] = javaw.to_string_lossy().into();
        perfil["javaArgs"] = format!("-Xmx{mb}M {}", p.java_args).into();
        raiz["selectedProfile"] = INSTANCIA.into();
        gravar_arquivo(&arq, format!("{raiz:#}").as_bytes())
    }
}

fn ler_json(caminho: &Path) -> Option<Value> {
    let b = fs::read(caminho).ok()?;
    // O instalador antigo, em PowerShell, gravava com BOM.
    serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok()
}

fn memoria(p: &Pacote, ram_mb: u64) -> u64 {
    // O Windows informa um pouco menos do que o pente tem, então 8 GB cai em "até 8".
    p.memoria[match ram_mb {
        0..=8_192 => 0,
        8_193..=16_384 => 1,
        _ => 2,
    }]
}

/// Troca ou acrescenta chaves na seção [General], preservando o resto.
fn mesclar_cfg(texto: &str, chaves: &[(&str, String)]) -> String {
    let texto = texto.strip_prefix('\u{feff}').unwrap_or(texto);
    let mut linhas: Vec<String> = texto.lines().map(Into::into).collect();
    let inicio = match linhas.iter().position(|l| l.trim() == "[General]") {
        Some(i) => i + 1,
        None => {
            linhas.insert(0, "[General]".into());
            1
        }
    };
    for (k, v) in chaves {
        let aspas = v.contains([',', ';', '"']);
        let nova = if aspas { format!("{k}=\"{}\"", v.replace('"', "\\\"")) } else { format!("{k}={v}") };
        let fim = linhas[inicio..].iter().position(|l| l.starts_with('[')).map_or(linhas.len(), |p| inicio + p);
        match linhas[inicio..fim].iter().position(|l| l.split('=').next() == Some(k)) {
            Some(i) => linhas[inicio + i] = nova,
            None => linhas.insert(inicio, nova),
        }
    }
    linhas.join("\n") + "\n"
}

pub fn agora_iso() -> String {
    iso(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

fn iso(s: u64) -> String {
    // Dias desde 1970 para data civil (algoritmo de Howard Hinnant).
    let z = s / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let a = yoe + era * 400 + u64::from(m <= 2);
    format!("{a:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", s / 3600 % 24, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn datas() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_709_210_096), "2024-02-29T12:34:56.000Z");
    }

    #[test]
    fn cfg_preserva_o_que_nao_e_nosso() {
        let antes = "[General]\nname=Meu\nJavaPath=velho\nnotes=oi\n[UI]\nJavaPath=outro\n";
        let depois = mesclar_cfg(antes, &[("JavaPath", "C:/j".into()), ("JvmArgs", "-Da=1,2".into())]);
        assert_eq!(depois, "[General]\nJvmArgs=\"-Da=1,2\"\nname=Meu\nJavaPath=C:/j\nnotes=oi\n[UI]\nJavaPath=outro\n");
    }

    #[test]
    fn pasta_de_instancias_trocada() {
        let d = std::env::temp_dir().join(format!("madness-cfg-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        assert_eq!(pasta_instancias_prism(&d), d.join("instances"));
        fs::write(d.join("prismlauncher.cfg"), "[General]\nInstanceDir=D:/Jogos/inst\n").unwrap();
        assert!(pasta_instancias_prism(&d).ends_with("Jogos/inst"));
        fs::remove_dir_all(&d).unwrap();
    }
}
