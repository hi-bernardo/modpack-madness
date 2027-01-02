//! O que depende do Windows: pastas, memória, processos, executáveis e diálogos.

use madness::launchers::Launcher;
use madness::{obter_launcher, Res};
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{
    FlashWindowEx, GetForegroundWindow, FLASHWINFO, FLASHW_ALL, FLASHW_TIMERNOFG, SW_HIDE, SW_SHOWNORMAL,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

pub fn pasta(variavel: &str) -> PathBuf {
    std::env::var_os(variavel).map(PathBuf::from).unwrap_or_default()
}

/// Onde o app guarda configuração, Java, registro e downloads.
pub fn pasta_do_app() -> PathBuf {
    pasta("LOCALAPPDATA").join("ModpackMadness")
}

pub fn dados_padrao(l: Launcher) -> PathBuf {
    pasta("APPDATA").join(match l {
        Launcher::Prism => "PrismLauncher",
        Launcher::Sk => ".minecraft",
    })
}

pub fn ram_mb() -> u64 {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // Sem a resposta, fica o valor para PC fraco.
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    m.ullTotalPhys / 1_048_576
}

/// Espaço livre no disco de `caminho`, mesmo que a pasta ainda não exista.
pub fn livre(caminho: &Path) -> Option<u64> {
    let existe = caminho.ancestors().find(|p| p.is_dir())?;
    let mut bytes = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(existe), Some(&mut bytes), None, None) }.ok()?;
    Some(bytes)
}

/// Um launcher aberto pode regravar a configuração por cima da nossa.
pub fn aberto(l: Launcher) -> bool {
    let alvo = match l {
        Launcher::Prism => "prismlauncher.exe",
        Launcher::Sk => "sklauncher.exe",
    };
    unsafe {
        let Ok(foto) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut achou = false;
        let mut mais = Process32FirstW(foto, &mut p).is_ok();
        while mais && !achou {
            let fim = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            achou = String::from_utf16_lossy(&p.szExeFile[..fim]).eq_ignore_ascii_case(alvo);
            mais = Process32NextW(foto, &mut p).is_ok();
        }
        let _ = CloseHandle(foto);
        achou
    }
}

pub fn executavel(l: Launcher, dados: &Path) -> Option<PathBuf> {
    let (programa, exe) = match l {
        Launcher::Prism => ("PrismLauncher", "prismlauncher.exe"),
        Launcher::Sk => ("SKlauncher", "SKlauncher.exe"),
    };
    let mut tentar = vec![dados.join(exe)]; // versão portátil
    for raiz in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)", "APPDATA"] {
        tentar.push(pasta(raiz).join("Programs").join(programa).join(exe));
        tentar.push(pasta(raiz).join(programa).join(exe));
    }
    if l == Launcher::Sk {
        tentar.push(pasta("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs\SKlauncher\SKlauncher.lnk"));
        tentar.push(pasta("APPDATA").join(r"sklauncher\SKlauncher.jar"));
    }
    tentar.into_iter().find(|p| p.is_absolute() && p.is_file()).or_else(|| no_registro(programa, exe))
}

fn no_registro(programa: &str, exe: &str) -> Option<PathBuf> {
    let ramos = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (raiz, ramo) in ramos {
        let Ok(chave) = RegKey::predef(raiz).open_subkey(ramo) else { continue };
        for sub in chave.enum_keys().flatten().filter_map(|n| chave.open_subkey(n).ok()) {
            let nome: String = sub.get_value("DisplayName").unwrap_or_default();
            if !nome.replace(' ', "").to_lowercase().contains(&programa.to_lowercase()) {
                continue;
            }
            let pasta: String = sub.get_value("InstallLocation").unwrap_or_default();
            let icone: String = sub.get_value("DisplayIcon").unwrap_or_default();
            let icone = PathBuf::from(icone.split(',').next().unwrap_or("").trim_matches('"'));
            for c in [Path::new(pasta.trim_matches('"')).join(exe), icone] {
                let certo = c.file_name().is_some_and(|n| n.eq_ignore_ascii_case(exe));
                if certo && c.is_absolute() && c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    None
}

/// Toca o som de pronto sem esperar terminar. Já foi gravado baixo e segue o volume do Windows.
pub fn tocar_cabra() {
    const SOM: &[u8] = include_bytes!("../recursos/cabra.wav");
    let _ = unsafe { PlaySoundW(PCWSTR(SOM.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

/// Pisca a janela e o botão na barra de tarefas. Se ela não estiver na frente, pisca até ser vista.
pub fn piscar(janela: HWND) {
    let na_frente = unsafe { GetForegroundWindow() } == janela;
    let info = FLASHWINFO {
        cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
        hwnd: janela,
        dwFlags: if na_frente { FLASHW_ALL } else { FLASHW_ALL | FLASHW_TIMERNOFG },
        uCount: if na_frente { 3 } else { 0 },
        dwTimeout: 0,
    };
    let _ = unsafe { FlashWindowEx(&info) };
}

/// Abre um programa, atalho, pasta ou página. Devolve se deu certo.
pub fn abrir(alvo: &str, argumentos: &str) -> bool {
    let r = unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(alvo), &HSTRING::from(argumentos), None, SW_SHOWNORMAL)
    };
    r.0 as usize > 32
}

/// Roda o instalador do launcher sem janelas e espera terminar. O Windows pede
/// permissão ao jogador se o instalador precisar.
pub fn instalar_launcher(l: Launcher, instalador: &Path) -> Res<PathBuf> {
    let (arquivo, args) = (HSTRING::from(instalador), HSTRING::from(l.argumentos_silenciosos()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(arquivo.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut codigo = 0;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteExW(&mut info).map_err(|e| {
            if e.code().0 as u32 & 0xffff == 1223 {
                "A permissão para instalar foi recusada.".to_string()
            } else {
                format!("O instalador do {} não abriu ({}).", l.nome(), e.message())
            }
        })?;
        if !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, INFINITE);
            let _ = GetExitCodeProcess(info.hProcess, &mut codigo);
            let _ = CloseHandle(info.hProcess);
        }
    }
    // Alguns instaladores terminam um pouco antes de os arquivos aparecerem.
    for _ in 0..20 {
        if let Some(exe) = executavel(l, &dados_padrao(l)) {
            let _ = std::fs::remove_file(instalador);
            return Ok(exe);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err(format!("O {} não foi instalado (código {codigo}). Tente pelo site: {}", l.nome(), l.site()))
}

/// Baixa e instala o launcher, se ele ainda não estiver no PC.
pub fn garantir_launcher(rede: &madness::rede::Rede, l: Launcher, prog: &madness::Progresso) -> Res<PathBuf> {
    if let Some(exe) = executavel(l, &dados_padrao(l)) {
        return Ok(exe);
    }
    let instalador = obter_launcher::baixar(rede, obter_launcher::API, l, &pasta_do_app(), prog)?;
    prog.etapa(&format!("Instalando o {}…", l.nome()), 0);
    instalar_launcher(l, &instalador)
}

/// Troca o próprio executável pelo `novo`. O antigo é apagado na próxima abertura.
pub fn trocar_app(novo: &Path) -> Res<PathBuf> {
    let eu = std::env::current_exe().map_err(|e| format!("Não achei o próprio app ({e})"))?;
    let velho = eu.with_extension("antigo");
    let _ = std::fs::remove_file(&velho);
    let erro = |e| madness::erro_arquivo("trocar", &eu, e);
    std::fs::rename(&eu, &velho).map_err(erro)?;
    if let Err(e) = std::fs::copy(novo, &eu) {
        let _ = std::fs::rename(&velho, &eu);
        return Err(erro(e));
    }
    Ok(eu)
}

/// O app antigo pode levar alguns segundos para terminar de fechar e soltar o arquivo.
pub fn limpar_app_antigo() {
    let Some(velho) = std::env::current_exe().ok().map(|eu| eu.with_extension("antigo")) else { return };
    if velho.exists() {
        std::thread::spawn(move || {
            for _ in 0..30 {
                if std::fs::remove_file(&velho).is_ok() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
    }
}

pub fn escolher_pasta(dono: HWND, titulo: &str) -> Option<PathBuf> {
    escolher(dono, titulo, true)
}

pub fn escolher_programa(dono: HWND, titulo: &str) -> Option<PathBuf> {
    escolher(dono, titulo, false)
}

fn escolher(dono: HWND, titulo: &str, pastas: bool) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetTitle(&HSTRING::from(titulo)).ok()?;
        let base = d.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
        if pastas {
            d.SetOptions(base | FOS_PICKFOLDERS).ok()?;
        } else {
            // Sem seguir atalhos: o .lnk escolhido já serve para abrir.
            d.SetOptions(base | FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS).ok()?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Programas"), pszSpec: w!("*.exe;*.lnk;*.jar") }]).ok()?;
        }
        d.Show(dono).ok()?;
        let nome = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = nome.to_string().ok();
        CoTaskMemFree(Some(nome.0 as _));
        s.map(PathBuf::from)
    }
}
