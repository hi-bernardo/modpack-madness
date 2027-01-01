//! O que depende do Windows: pastas, memória, processos e executáveis.

use madness::launchers::Launcher;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

pub fn largo(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn pasta(variavel: &str) -> PathBuf {
    std::env::var_os(variavel).map(PathBuf::from).unwrap_or_default()
}

pub fn dados_padrao(l: Launcher) -> PathBuf {
    pasta("APPDATA").join(match l {
        Launcher::Prism => "PrismLauncher",
        Launcher::Sk => ".minecraft",
    })
}

pub fn ram_mb() -> u64 {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        m.ullTotalPhys / 1_048_576
    }
}

/// Um launcher aberto pode regravar a configuração por cima da nossa.
pub fn aberto(l: Launcher) -> bool {
    let alvo = match l {
        Launcher::Prism => "prismlauncher.exe",
        Launcher::Sk => "sklauncher.exe",
    };
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if foto == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut achou = false;
        let mut mais = Process32FirstW(foto, &mut p);
        while mais != 0 && !achou {
            let fim = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            achou = String::from_utf16_lossy(&p.szExeFile[..fim]).eq_ignore_ascii_case(alvo);
            mais = Process32NextW(foto, &mut p);
        }
        CloseHandle(foto);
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
    const RAMOS: [(winreg::HKEY, &str); 3] = [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (raiz, ramo) in RAMOS {
        let Ok(chave) = RegKey::predef(raiz).open_subkey(ramo) else { continue };
        for sub in chave.enum_keys().flatten().filter_map(|n| chave.open_subkey(n).ok()) {
            let nome: String = sub.get_value("DisplayName").unwrap_or_default();
            if !nome.replace(' ', "").to_lowercase().contains(&programa.to_lowercase()) {
                continue;
            }
            let pasta: String = sub.get_value("InstallLocation").unwrap_or_default();
            let caminho = Path::new(pasta.trim_matches('"')).join(exe);
            if caminho.is_absolute() && caminho.is_file() {
                return Some(caminho);
            }
        }
    }
    None
}

/// Abre um programa, atalho, pasta ou página. Devolve se deu certo.
pub fn abrir(alvo: &str, argumentos: &str) -> bool {
    let (op, alvo, args) = (largo("open"), largo(alvo), largo(argumentos));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            alvo.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as usize > 32
}
