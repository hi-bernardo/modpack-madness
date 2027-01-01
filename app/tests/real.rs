//! Instala o modpack inteiro de verdade, com Adoptium, NeoForge e Modrinth.
//! Roda no CI do Windows: `cargo test --test real -- --ignored`.
#![cfg(windows)]

use madness::launchers::{Fonte, Launcher, Trabalho, MAVEN};
use madness::rede::{sha512_arquivo, Rede};
use madness::{java, Progresso};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write;

const INDICE: &str = include_str!("dados/modrinth.index.json");

#[test]
#[ignore = "baixa quase 1 GB"]
fn instala_o_pacote_inteiro() {
    let raiz = std::env::temp_dir().join("madness real é");
    let _ = fs::remove_dir_all(&raiz);
    fs::create_dir_all(&raiz).unwrap();
    let rede = Rede::nova().unwrap();
    let pack = raiz.join("teste.mrpack");
    let mut z = zip::ZipWriter::new(File::create(&pack).unwrap());
    z.start_file("modrinth.index.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(INDICE.as_bytes()).unwrap();
    z.finish().unwrap();
    let indice: Value = serde_json::from_str(INDICE).unwrap();

    for (launcher, pasta) in [(Launcher::Prism, "prism"), (Launcher::Sk, ".minecraft")] {
        let dados = raiz.join(pasta);
        let t = Trabalho {
            rede: &rede,
            launcher,
            dados: &dados,
            local: &raiz.join("local"),
            ram_mb: 16000,
            reparar: false,
            prog: &Progresso::default(),
            livre: &|_| None,
            api_java: java::API,
            maven: MAVEN,
        };
        let inicio = std::time::Instant::now();
        t.executar(Fonte::Arquivo(&pack)).unwrap();
        println!("{}: {:?}", launcher.nome(), inicio.elapsed());
        let jogo = launcher.jogo(&dados);
        let mut quantos = 0;
        for f in indice["files"].as_array().unwrap() {
            let local = jogo.join(f["path"].as_str().unwrap());
            if f["env"]["client"] == "unsupported" {
                assert!(!local.exists(), "{}", local.display());
            } else {
                assert_eq!(sha512_arquivo(&local).as_deref(), f["hashes"]["sha512"].as_str(), "{}", local.display());
                quantos += 1;
            }
        }
        assert_eq!(fs::read_dir(jogo.join("mods")).unwrap().count(), quantos);
        // De novo, não há nada a fazer.
        let inicio = std::time::Instant::now();
        t.executar(Fonte::Arquivo(&pack)).unwrap();
        println!("{} de novo, com {quantos} mods: {:?}", launcher.nome(), inicio.elapsed());
    }
    let mc = raiz.join(".minecraft");
    assert!(mc.join("versions/neoforge-21.1.269/neoforge-21.1.269.json").is_file());
    let p: Value = serde_json::from_slice(&fs::read(mc.join("launcher_profiles.json")).unwrap()).unwrap();
    assert_eq!(p["profiles"].as_object().unwrap().len(), 1, "{p:#}");
    let javaw = p["profiles"]["ModpackMadness-NeoForge"]["javaDir"].as_str().unwrap();
    assert!(std::path::Path::new(javaw).is_file());
    fs::remove_dir_all(&raiz).unwrap();
}
