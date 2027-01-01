//! Instala de verdade, usando Adoptium, NeoForge e Modrinth.
//! Roda no CI do Windows: `cargo test --test real -- --ignored`.
#![cfg(windows)]

use madness::launchers::{Fonte, Launcher, Trabalho, MAVEN};
use madness::rede::Rede;
use madness::{java, Progresso};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Write;

#[test]
#[ignore = "usa a internet e demora"]
fn instala_de_verdade() {
    let raiz = std::env::temp_dir().join("madness real é");
    let _ = fs::remove_dir_all(&raiz);
    fs::create_dir_all(&raiz).unwrap();
    let rede = Rede::nova().unwrap();

    let url = "https://api.modrinth.com/v2/project/ferrite-core/version?loaders=%5B%22neoforge%22%5D&game_versions=%5B%221.21.1%22%5D";
    let f = rede.json(url).unwrap()[0]["files"][0].clone();
    let nome = f["filename"].as_str().unwrap();
    let indice = json!({"formatVersion": 1, "game": "minecraft", "versionId": "teste",
        "dependencies": {"minecraft": "1.21.1", "neoforge": "21.1.269"},
        "files": [{"path": format!("mods/{nome}"), "hashes": f["hashes"], "fileSize": f["size"], "downloads": [f["url"]]}]});
    let pack = raiz.join("teste.mrpack");
    let mut z = zip::ZipWriter::new(File::create(&pack).unwrap());
    z.start_file("modrinth.index.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(indice.to_string().as_bytes()).unwrap();
    z.finish().unwrap();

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
            api_java: java::API,
            maven: MAVEN,
        };
        assert_eq!(t.executar(Fonte::Arquivo(&pack)).unwrap(), "teste");
        assert!(launcher.jogo(&dados).join("mods").join(nome).is_file());
    }
    let mc = raiz.join(".minecraft");
    assert!(mc.join("versions/neoforge-21.1.269/neoforge-21.1.269.json").is_file());
    let p: Value = serde_json::from_slice(&fs::read(mc.join("launcher_profiles.json")).unwrap()).unwrap();
    assert_eq!(p["profiles"].as_object().unwrap().len(), 1, "{p:#}");
    let javaw = p["profiles"]["ModpackMadness-NeoForge"]["javaDir"].as_str().unwrap();
    assert!(std::path::Path::new(javaw).is_file());
    fs::remove_dir_all(&raiz).unwrap();
}
