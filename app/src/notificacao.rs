//! Aviso do Windows quando sai versão nova. O app não fica aberto: o Agendador de
//! Tarefas o chama com `--verificar`, ele consulta uma vez, avisa se precisar e sai.

use crate::estado::{consulta, registrar, Estado};
use crate::sistema;
use madness::{aviso, instalar::gravar_arquivo, pacote, Res};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const TAREFA: &str = "ModpackMadness";
const PROTOCOLO: &str = "modpackmadness";
const ID: &str = "ModpackMadness";

/// Ligar e desligar mexem nos mesmos lugares.
static VEZ: Mutex<()> = Mutex::new(());

fn arquivo() -> PathBuf {
    sistema::pasta_do_app().join("aviso.json")
}

fn ler() -> Value {
    std::fs::read(arquivo()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
}

fn anotar(chave: &str, valor: Value) -> Res<()> {
    static ESCRITA: Mutex<()> = Mutex::new(());
    let _so_um = ESCRITA.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = ler();
    v[chave] = valor;
    gravar_arquivo(&arquivo(), v.to_string().as_bytes())
}

pub fn ligado() -> bool {
    ler()["desligado"] != true
}

fn schtasks(args: &[&str]) -> Res<()> {
    // Caminho inteiro, para não rodar um programa de mesmo nome da pasta de downloads.
    let exe = sistema::pasta("SystemRoot").join(r"System32\schtasks.exe");
    const SEM_JANELA: u32 = 0x0800_0000;
    let r = Command::new(exe).args(args).creation_flags(SEM_JANELA).output().map_err(|e| e.to_string())?;
    if r.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&r.stderr).trim().to_string()) }
}

/// Cópia do app num lugar fixo, para o aviso funcionar mesmo se o jogador apagar ou
/// mover o que ele baixou. Só é trocada por um app que se sabe ser o mais novo.
fn copia_fixa(em_dia: bool) -> Res<PathBuf> {
    let fixa = sistema::pasta_do_app().join("ModpackMadness.exe");
    let eu = std::env::current_exe().map_err(|e| e.to_string())?;
    let sou_ela = matches!((eu.canonicalize(), fixa.canonicalize()), (Ok(a), Ok(b)) if a == b);
    if !sou_ela && (em_dia || !fixa.is_file()) {
        let novo = std::fs::read(&eu).map_err(|e| e.to_string())?;
        if std::fs::read(&fixa).ok().as_ref() != Some(&novo) {
            gravar_arquivo(&fixa, &novo)?;
        }
    }
    Ok(fixa)
}

/// Agenda a verificação, se ainda não estiver agendada.
fn agendar(em_dia: bool) -> Res<()> {
    let exe = copia_fixa(em_dia)?.to_string_lossy().into_owned();
    if ler()["exe"] == exe.as_str() {
        return Ok(());
    }
    let icone = sistema::pasta_do_app().join("aviso.png");
    gravar_arquivo(&icone, include_bytes!("../recursos/aviso.png"))?;
    let classes = |nome: &str, valores: &[(&str, &str)]| -> std::io::Result<()> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\{nome}"))?;
        valores.iter().try_for_each(|(n, v)| k.set_value(n, v))
    };
    // O endereço só abre o app. Nada do que vier nele é repassado.
    let comando = format!("\"{exe}\"");
    classes(
        &format!(r"AppUserModelId\{ID}"),
        &[("DisplayName", "Modpack Madness"), ("IconUri", &icone.to_string_lossy())],
    )
    .and_then(|_| classes(PROTOCOLO, &[("", "URL:Modpack Madness"), ("URL Protocol", "")]))
    .and_then(|_| classes(&format!(r"{PROTOCOLO}\shell\open\command"), &[("", &comando)]))
    .map_err(|e| e.to_string())?;

    let xml = sistema::pasta_do_app().join("tarefa.xml");
    let utf16: Vec<u8> =
        "\u{feff}".encode_utf16().chain(aviso::tarefa(&exe).encode_utf16()).flat_map(u16::to_le_bytes).collect();
    gravar_arquivo(&xml, &utf16)?;
    let r = schtasks(&["/Create", "/TN", TAREFA, "/XML", &xml.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&xml);
    r?;
    anotar("exe", json!(exe))
}

fn desfazer() -> Res<()> {
    if ler()["exe"].is_null() {
        return Ok(());
    }
    schtasks(&["/Delete", "/TN", TAREFA, "/F"])?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for chave in [format!(r"AppUserModelId\{ID}"), PROTOCOLO.to_string()] {
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{chave}"));
    }
    anotar("exe", Value::Null)
}

/// Deixa o Windows de acordo com a escolha do jogador. Falhar não atrapalha o resto do app.
pub fn preparar(em_dia: bool) {
    std::thread::spawn(move || {
        let _vez = VEZ.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = if ligado() { agendar(em_dia) } else { desfazer() } {
            registrar(&format!("aviso: {e}"));
        }
    });
}

pub fn ligar(sim: bool, em_dia: bool) {
    if let Err(e) = anotar("desligado", json!(!sim)) {
        registrar(&format!("aviso: {e}"));
    }
    preparar(em_dia);
}

fn mostrar(tag: &str) -> windows::core::Result<()> {
    let x = XmlDocument::new()?;
    x.LoadXml(&HSTRING::from(aviso::mensagem(tag, PROTOCOLO)))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(ID))?
        .Show(&ToastNotification::CreateToastNotification(&x)?)
}

/// O que a tarefa agendada roda.
pub fn verificar() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let instaladas: Vec<String> = Estado::carregar(None).situacao.into_iter().filter_map(|s| s.versao).collect();
    let r = if instaladas.is_empty() || !ligado() {
        // O modpack foi apagado: não há mais o que avisar.
        desfazer()
    } else {
        avisar_se_saiu(&instaladas)
    };
    if let Err(e) = r {
        registrar(&format!("aviso: {e}"));
    }
}

fn avisar_se_saiu(instaladas: &[String]) -> Res<()> {
    let (rede, api) = consulta();
    let Some(p) = pacote::consultar(&rede?.impaciente(), &api)?.pacote else { return Ok(()) };
    if !aviso::deve_avisar(instaladas, &p.tag, ler()["avisada"].as_str().unwrap_or("")) {
        return Ok(());
    }
    mostrar(&p.tag).map_err(|e| e.message())?;
    registrar(&format!("aviso: saiu {}", p.tag));
    anotar("avisada", json!(p.tag))?;
    // O Windows pode perder o aviso se o processo acabar na mesma hora.
    std::thread::sleep(std::time::Duration::from_secs(1));
    Ok(())
}
