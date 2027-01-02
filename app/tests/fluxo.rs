//! Fluxo completo contra um servidor local, com pacotes feitos na hora.

use madness::instalar::Manifesto;
use madness::launchers::{Fonte, Launcher, Trabalho};
use madness::obter_launcher;
use madness::pacote::consultar;
use madness::rede::{sha512_bytes, Rede};
use madness::Progresso;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zip::write::SimpleFileOptions;

type Pedidos = Arc<Mutex<Vec<String>>>;

struct Servidor {
    base: String,
    paginas: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pedidos: Pedidos,
}

impl Servidor {
    fn novo() -> Servidor {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let paginas: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let pedidos: Pedidos = Arc::default();
        let (p, r) = (paginas.clone(), pedidos.clone());
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut linhas = BufReader::new(c.try_clone().unwrap()).lines();
                let alvo = linhas.next().unwrap().unwrap().split(' ').nth(1).unwrap().to_string();
                let mut pular = 0;
                while let Some(Ok(l)) = linhas.next().filter(|l| l.as_ref().is_ok_and(|l| !l.is_empty())) {
                    if let Some(v) = l.to_lowercase().strip_prefix("range: bytes=") {
                        pular = v.trim_end_matches('-').parse().unwrap();
                    }
                }
                let corpo = p.lock().unwrap().get(&alvo).cloned();
                let (s, b) = match corpo {
                    None => ("404 Nada", vec![]),
                    Some(b) if pular > 0 => ("206 Parte", b[pular..].to_vec()),
                    Some(b) => ("200 OK", b),
                };
                let _ = write!(c, "HTTP/1.1 {s}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len());
                // Arquivos "cai" perdem a conexão na metade na primeira vez.
                let fim = if alvo.contains("cai") && pular == 0 { b.len() / 2 } else { b.len() };
                let _ = c.write_all(&b[..fim]);
                r.lock().unwrap().push(if pular > 0 { format!("{alvo}+{pular}") } else { alvo });
            }
        });
        Servidor { base, paginas, pedidos }
    }
    fn por(&self, caminho: &str, b: impl Into<Vec<u8>>) {
        self.paginas.lock().unwrap().insert(caminho.into(), b.into());
    }
    fn pedidos(&self) -> Vec<String> {
        let mut v = std::mem::take(&mut *self.pedidos.lock().unwrap());
        v.sort();
        v
    }
}

fn zipar(arquivos: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, b) in arquivos {
        z.start_file(*n, SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Publica uma versão com os mods dados (nome, conteúdo) e arquivos internos.
fn publicar(s: &Servidor, tag: &str, mods: &[(&str, &str)], dentro: &[(&str, &[u8])]) {
    publicar_com(s, tag, mods, dentro, 4000);
}

fn publicar_com(s: &Servidor, tag: &str, mods: &[(&str, &str)], dentro: &[(&str, &[u8])], mb: u64) {
    let mut files: Vec<Value> = mods
        .iter()
        .map(|(n, c)| {
            let url = format!("/{}-{c}", n.replace(' ', "_"));
            s.por(&url, *c);
            json!({"path": if n.ends_with(".zip") { format!("shaderpacks/{n}") } else { format!("mods/{n}") }, "fileSize": c.len(),
                   "hashes": {"sha1": "", "sha512": sha512_bytes(c.as_bytes())},
                   "downloads": [format!("{}{url}", s.base)]})
        })
        .collect();
    files.push(json!({"path": "mods/servidor.jar", "env": {"client": "unsupported", "server": "required"}}));
    let indice = json!({"formatVersion": 1, "game": "minecraft", "versionId": tag, "files": files,
        "dependencies": {"minecraft": "1.21.1", "neoforge": "21.1.269"}})
    .to_string();
    let extra = json!({"java_args": "-XX:+UseG1GC", "memoria_mb": {"ate_8gb": mb}}).to_string();
    let mut tudo: Vec<(&str, &[u8])> = vec![("modrinth.index.json", indice.as_bytes()), ("madness.json", extra.as_bytes())];
    tudo.extend_from_slice(dentro);
    s.por("/pack", zipar(&tudo));
    let api = json!([{"tag_name": tag, "draft": false, "prerelease": false,
        "assets": [{"name": "Modpack-Madness.mrpack", "browser_download_url": format!("{}/pack", s.base)}]}]);
    s.por("/api", api.to_string());
}

struct Pc {
    raiz: PathBuf,
    livre: u64,
    prog: Progresso,
}

impl Pc {
    fn novo(nome: &str) -> Pc {
        let raiz = std::env::temp_dir().join(format!("madness-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        // Java já presente, como deixado pelo instalador antigo.
        let j = raiz.join("local/GraalVM/jdk-21");
        fs::create_dir_all(j.join("bin")).unwrap();
        fs::write(j.join("release"), "JAVA_VERSION=\"21.0.5\"\n").unwrap();
        fs::write(j.join("bin/javaw.exe"), "").unwrap();
        Pc { raiz, livre: u64::MAX, prog: Progresso::default() }
    }
    fn dados(&self) -> PathBuf {
        self.raiz.join("dados")
    }
    fn rodar(&self, s: &Servidor, l: Launcher, reparar: bool) -> Result<String, String> {
        let rede = Rede::para_teste()?;
        let v = consultar(&rede, &format!("{}/api", s.base))?.pacote.expect("release");
        Trabalho {
            rede: &rede,
            launcher: l,
            dados: &self.dados(),
            local: &self.raiz.join("local"),
            ram_mb: 8000,
            reparar,
            prog: &self.prog,
            livre: &|_| Some(self.livre),
            api_java: &format!("{}/java", s.base),
            maven: &format!("{}/maven", s.base),
        }
        .executar(Fonte::Publicada(&v))
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.raiz);
    }
}

fn ler(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|_| "<não existe>".into())
}

#[test]
fn prism_instala_atualiza_e_repara() {
    let (s, pc) = (Servidor::novo(), Pc::novo("prism"));
    let inst = pc.dados().join("instances/ModpackMadness-NeoForge");
    let jogo = inst.join(".minecraft");

    let v1: &[(&str, &[u8])] = &[
        ("overrides/config/a.toml", b"a1"),
        ("overrides/config/b.toml", b"b1"),
        ("overrides/options.txt", b"padrao"),
        ("client-overrides/config/b.toml", b"b-cliente"),
    ];
    publicar(&s, "v2.0", &[("fica.jar", "fica"), ("muda.jar", "m1"), ("sai.jar", "sai")], v1);
    assert_eq!(pc.rodar(&s, Launcher::Prism, false).unwrap(), "v2.0");
    assert_eq!(ler(&jogo.join("mods/muda.jar")), "m1");
    assert_eq!(ler(&jogo.join("config/b.toml")), "b-cliente");
    assert!(!jogo.join("mods/servidor.jar").exists());
    assert!(!jogo.join(".madness-tmp").exists());
    let cfg = ler(&inst.join("instance.cfg"));
    for l in ["MaxMemAlloc=4000", "JvmArgs=-XX:+UseG1GC", "OverrideJavaLocation=true", "name=Modpack Madness"] {
        assert!(cfg.lines().any(|x| x == l), "{l}\n{cfg}");
    }
    let mmc: Value = serde_json::from_str(&ler(&inst.join("mmc-pack.json"))).unwrap();
    assert_eq!(mmc["components"][1], json!({"uid": "net.neoforged", "version": "21.1.269"}));

    // O jogador joga, muda coisas e coloca um mod próprio.
    for (c, t) in [
        ("options.txt", "teclas dele"),
        ("config/a.toml", "a dele"),
        ("config/b.toml", "b dele"),
        ("saves/mundo/level.dat", "mundo"),
        ("mods/extra.jar", "extra"),
    ] {
        fs::create_dir_all(jogo.join(c).parent().unwrap()).unwrap();
        fs::write(jogo.join(c), t).unwrap();
    }
    fs::write(inst.join("instance.cfg"), cfg.replace("MaxMemAlloc=4000", "MaxMemAlloc=5000")).unwrap();
    s.pedidos();

    let v2: &[(&str, &[u8])] = &[
        ("overrides/config/a.toml", b"a1"),
        ("overrides/config/b.toml", b"b2"),
        ("overrides/options.txt", b"padrao novo"),
    ];
    publicar(&s, "v2.1", &[("fica.jar", "fica"), ("muda.jar", "m2"), ("novo.jar", "novo")], v2);
    assert_eq!(pc.rodar(&s, Launcher::Prism, false).unwrap(), "v2.1");
    // Só baixou o que mudou.
    assert_eq!(s.pedidos(), ["/api", "/muda.jar-m2", "/novo.jar-novo", "/pack"]);
    for (c, t) in [
        ("options.txt", "teclas dele"),
        ("config/a.toml", "a dele"),
        ("config/b.toml", "b2"),
        ("saves/mundo/level.dat", "mundo"),
        ("mods/extra.jar", "extra"),
        ("mods/muda.jar", "m2"),
        ("mods/novo.jar", "novo"),
        ("mods/sai.jar", "<não existe>"),
    ] {
        assert_eq!(ler(&jogo.join(c)), t, "{c}");
    }
    assert!(ler(&inst.join("instance.cfg")).contains("MaxMemAlloc=5000"));

    // Mod corrompido com o mesmo tamanho: só o reparo percebe.
    fs::write(jogo.join("mods/fica.jar"), "f1ca").unwrap();
    pc.rodar(&s, Launcher::Prism, true).unwrap();
    assert_eq!(ler(&jogo.join("mods/fica.jar")), "fica");
    assert_eq!(ler(&jogo.join("config/a.toml")), "a1");
    assert_eq!(ler(&jogo.join("options.txt")), "teclas dele");
    assert_eq!(ler(&jogo.join("mods/extra.jar.disabled")), "extra");
    assert_eq!(ler(&jogo.join("saves/mundo/level.dat")), "mundo");
}

#[test]
fn download_ruim_nao_estraga_o_que_esta_instalado() {
    let (s, pc) = (Servidor::novo(), Pc::novo("ruim"));
    let jogo = Launcher::Prism.jogo(&pc.dados());
    publicar(&s, "v2.0", &[("a.jar", "a1"), ("b.jar", "b1")], &[]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();

    publicar(&s, "v2.1", &[("a.jar", "a2"), ("b.jar", "b2")], &[]);
    s.por("/b.jar-b2", "lixo");
    let e = pc.rodar(&s, Launcher::Prism, false).unwrap_err();
    assert!(e.contains("corrompido"), "{e}");
    assert_eq!((ler(&jogo.join("mods/a.jar")), ler(&jogo.join("mods/b.jar"))), ("a1".into(), "b1".into()));
    assert_eq!(Manifesto::ler(&jogo).unwrap().versao, "v2.0");

    // Ao tentar de novo, aproveita o que já tinha baixado.
    s.por("/b.jar-b2", "b2");
    s.pedidos();
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    assert_eq!(s.pedidos(), ["/api", "/b.jar-b2", "/pack"]);
    assert_eq!(ler(&jogo.join("mods/b.jar")), "b2");
}

#[test]
fn pacote_malicioso_e_recusado() {
    let (s, pc) = (Servidor::novo(), Pc::novo("fora"));
    publicar(&s, "v2.0", &[("../../fora.jar", "x")], &[]);
    assert!(pc.rodar(&s, Launcher::Prism, false).unwrap_err().contains("Caminho inválido"));
    assert!(!pc.dados().exists());
}

#[test]
fn mod_desativado_continua_desativado() {
    let (s, pc) = (Servidor::novo(), Pc::novo("desativado"));
    let mods = Launcher::Prism.jogo(&pc.dados()).join("mods");
    publicar(&s, "v2.0", &[("a.jar", "a1")], &[]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    fs::rename(mods.join("a.jar"), mods.join("a.jar.disabled")).unwrap();
    publicar(&s, "v2.1", &[("a.jar", "a1"), ("b.jar", "b")], &[]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    assert!(!mods.join("a.jar").exists() && mods.join("b.jar").exists());
    pc.rodar(&s, Launcher::Prism, true).unwrap();
    assert!(mods.join("a.jar").exists() && !mods.join("a.jar.disabled").exists());
}

#[test]
fn sklauncher_preserva_outros_perfis() {
    let (s, pc) = (Servidor::novo(), Pc::novo("sk"));
    let mc = pc.dados();
    // NeoForge já instalado; a instalação de verdade é testada em `real.rs`.
    let v = mc.join("versions/neoforge-21.1.269");
    fs::create_dir_all(&v).unwrap();
    fs::write(v.join("neoforge-21.1.269.json"), "{}").unwrap();
    // Com BOM, como o instalador antigo gravava.
    let antigo = "\u{feff}{\"profiles\":{\"abc\":{\"name\":\"Outro\"}},\"clientToken\":\"t\",\"version\":6}";
    fs::write(mc.join("launcher_profiles.json"), antigo).unwrap();
    publicar(&s, "v2.0", &[("a.jar", "a1")], &[]);
    pc.rodar(&s, Launcher::Sk, false).unwrap();

    let p: Value = serde_json::from_str(&ler(&mc.join("launcher_profiles.json"))).unwrap();
    assert_eq!((&p["profiles"]["abc"]["name"], &p["clientToken"]), (&json!("Outro"), &json!("t")));
    let nosso = &p["profiles"]["ModpackMadness-NeoForge"];
    assert_eq!(nosso["lastVersionId"], "neoforge-21.1.269");
    assert_eq!(nosso["javaArgs"], "-Xmx4000M -XX:+UseG1GC");
    assert_eq!(p["selectedProfile"], "ModpackMadness-NeoForge");
    assert_eq!(ler(&Path::new(nosso["gameDir"].as_str().unwrap()).join("mods/a.jar")), "a1");
}

#[test]
fn memoria_acompanha_o_pacote_ate_o_jogador_mudar() {
    for l in [Launcher::Prism, Launcher::Sk] {
        let (s, pc) = (Servidor::novo(), Pc::novo(&format!("memoria-{l:?}")));
        let v = pc.dados().join("versions/neoforge-21.1.269");
        fs::create_dir_all(&v).unwrap();
        fs::write(v.join("neoforge-21.1.269.json"), "{}").unwrap();
        let (arq, chave) = match l {
            Launcher::Prism => (pc.dados().join("instances/ModpackMadness-NeoForge/instance.cfg"), "MaxMemAlloc="),
            Launcher::Sk => (pc.dados().join("launcher_profiles.json"), "\"memoryMax\": "),
        };
        let passo = |tag: &str, mb: u64, fica: u64| {
            publicar_com(&s, tag, &[("a.jar", "a")], &[], mb);
            pc.rodar(&s, l, false).unwrap();
            let t = ler(&arq);
            assert!(t.contains(&format!("{chave}{fica}")), "{tag} {l:?}: {t}");
            t
        };
        let t = passo("v2.0", 4096, 4096);
        // Instalado por um app que ainda não anotava a memória.
        let m = l.jogo(&pc.dados()).join(".madness.json");
        fs::write(&m, ler(&m).replace("\"memoria\":4096", "\"x\":0")).unwrap();
        assert!(t.contains("4096") && ler(&m).contains("\"x\""));
        passo("v2.1", 3500, 3500);
        let t = passo("v2.2", 3000, 3000);
        fs::write(&arq, t.replace(&format!("{chave}3000"), &format!("{chave}5000"))).unwrap();
        passo("v2.3", 2500, 5000);
        passo("v2.4", 2000, 5000);
    }
}

#[test]
fn shader_e_config_trocados_pelo_jogador() {
    let (s, pc) = (Servidor::novo(), Pc::novo("shader"));
    let jogo = Launcher::Prism.jogo(&pc.dados());
    let iris = jogo.join("config/iris.properties");
    publicar(&s, "v2.0", &[("s v1.zip", "s")], &[("overrides/config/iris.properties", b"shaderPack=s")]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    fs::write(&iris, "shaderPack=outro").unwrap();
    publicar(&s, "v2.1", &[("s v1.zip", "s")], &[("overrides/config/iris.properties", b"shaderPack=s")]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    assert_eq!(ler(&iris), "shaderPack=outro");
    assert_eq!(ler(&jogo.join("shaderpacks/s v1.zip")), "s");
}

#[test]
fn conexao_que_cai_continua_de_onde_parou() {
    let (s, pc) = (Servidor::novo(), Pc::novo("cai"));
    let conteudo = "x".repeat(200_000);
    publicar(&s, "v2.0", &[("cai.jar", &conteudo)], &[]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    assert_eq!(ler(&Launcher::Prism.jogo(&pc.dados()).join("mods/cai.jar")), conteudo);
    assert!(s.pedidos().iter().any(|p| p.ends_with("+100000")), "deveria ter continuado");
}

#[test]
fn sem_espaco_ou_cancelado_nao_mexe_em_nada() {
    let (s, mut pc) = (Servidor::novo(), Pc::novo("espaco"));
    publicar(&s, "v2.0", &[("a.jar", "a")], &[]);
    pc.livre = 1000;
    let e = pc.rodar(&s, Launcher::Prism, false).unwrap_err();
    assert!(e.contains("Falta espaço"), "{e}");
    pc.livre = u64::MAX;
    pc.prog.cancelar.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(pc.rodar(&s, Launcher::Prism, false).unwrap_err(), madness::CANCELADO);
    assert!(!pc.dados().exists());
}

#[test]
fn baixa_o_instalador_do_launcher() {
    let (s, pc) = (Servidor::novo(), Pc::novo("launcher"));
    s.por("/setup", "MZ programa");
    let r = json!({"tag_name": "11", "assets": [
        {"name": "PrismLauncher-Windows-MSVC-arm64-Setup-11.exe", "browser_download_url": "http://x"},
        {"name": "PrismLauncher-Windows-MSVC-Setup-11.exe", "browser_download_url": format!("{}/setup", s.base)}]});
    s.por("/PrismLauncher/PrismLauncher/releases/latest", r.to_string());
    let rede = Rede::para_teste().unwrap();
    let f = obter_launcher::baixar(&rede, &s.base, Launcher::Prism, &pc.raiz, &pc.prog).unwrap();
    assert_eq!(ler(&f), "MZ programa");
    s.por("/setup", "<html>");
    assert!(obter_launcher::baixar(&rede, &s.base, Launcher::Prism, &pc.raiz, &pc.prog).is_err());
}

#[cfg(windows)]
#[test]
fn jogo_aberto_e_percebido_antes_de_mexer() {
    use std::os::windows::fs::OpenOptionsExt;
    let (s, pc) = (Servidor::novo(), Pc::novo("aberto"));
    let mods = Launcher::Prism.jogo(&pc.dados()).join("mods");
    publicar(&s, "v2.0", &[("a.jar", "a1"), ("b.jar", "b1")], &[]);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    publicar(&s, "v2.1", &[("a.jar", "a2"), ("b.jar", "b2")], &[]);
    // Como o Java abre: leitura e escrita liberadas, apagar não.
    let preso = fs::OpenOptions::new().read(true).share_mode(3).open(mods.join("b.jar")).unwrap();
    let e = pc.rodar(&s, Launcher::Prism, false).unwrap_err();
    assert!(e.contains("Minecraft está aberto"), "{e}");
    assert_eq!(ler(&mods.join("a.jar")), "a1");
    drop(preso);
    pc.rodar(&s, Launcher::Prism, false).unwrap();
    assert_eq!(ler(&mods.join("b.jar")), "b2");
}
