//! Baixa o instalador oficial de um launcher que não está no PC.

use crate::launchers::Launcher;
use crate::pacote::{versao_de, Versao};
use crate::rede::Rede;
use crate::{erro_arquivo, Progresso, Res, CANCELADO};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const API: &str = "https://api.github.com/repos";

impl Launcher {
    fn repositorio(self) -> &'static str {
        match self {
            Launcher::Prism => "PrismLauncher/PrismLauncher",
            Launcher::Sk => "sklauncher/installer",
        }
    }

    /// Link fixo, para quando a consulta ao GitHub falhar.
    fn reserva(self) -> &'static str {
        match self {
            Launcher::Prism => "https://github.com/PrismLauncher/PrismLauncher/releases/download/11.0.2/PrismLauncher-Windows-MSVC-Setup-11.0.2.exe",
            Launcher::Sk => "https://github.com/sklauncher/installer/releases/download/latest/SKlauncher_3.2.18_Setup.exe",
        }
    }

    pub fn site(self) -> &'static str {
        match self {
            Launcher::Prism => "https://prismlauncher.org/download/windows/",
            Launcher::Sk => "https://skmedix.pl/downloads",
        }
    }

    /// Argumentos para instalar sem janelas, na pasta padrão do launcher.
    pub fn argumentos_silenciosos(self) -> &'static str {
        match self {
            Launcher::Prism => "/S",
            Launcher::Sk => "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART",
        }
    }

    fn e_instalador(self, nome: &str) -> bool {
        match self {
            // Há também versões para ARM e MinGW.
            Launcher::Prism => nome.starts_with("PrismLauncher-Windows-MSVC-Setup-") && nome.ends_with(".exe"),
            Launcher::Sk => nome.starts_with("SKlauncher") && nome.ends_with("Setup.exe"),
        }
    }
}

/// Deixa o instalador em `pasta` e devolve o caminho dele.
pub fn baixar(rede: &Rede, api: &str, l: Launcher, pasta: &Path, prog: &Progresso) -> Res<PathBuf> {
    let texto = format!("Baixando o {}…", l.nome());
    prog.etapa(&texto, 0);
    let destino = pasta.join(format!("instalar-{}.exe", if l == Launcher::Prism { "prism" } else { "sklauncher" }));
    let achado = rede
        .json(&format!("{api}/{}/releases/latest", l.repositorio()))
        .ok()
        .and_then(|r| versao_de(&r, |n| l.e_instalador(n)));
    let tentar = |v: &Versao| {
        prog.etapa(&texto, v.tamanho);
        rede.baixar(&v.url, &destino, v.hash.as_ref(), prog)
    };
    let reserva = Versao { tag: String::new(), url: l.reserva().into(), hash: None, tamanho: 0 };
    match achado.as_ref().map(&tentar) {
        Some(Ok(())) => {}
        Some(Err(e)) if e == CANCELADO => return Err(e),
        _ => tentar(&reserva)?,
    }
    let mut inicio = [0u8; 2];
    let lido = std::fs::File::open(&destino).and_then(|mut f| f.read_exact(&mut inicio));
    lido.map_err(|e| erro_arquivo("abrir", &destino, e))?;
    if &inicio != b"MZ" {
        let _ = std::fs::remove_file(&destino);
        return Err(format!("O download do {} não veio como programa. Tente pelo site.", l.nome()));
    }
    Ok(destino)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn reconhece_os_instaladores() {
        assert!(Launcher::Prism.e_instalador("PrismLauncher-Windows-MSVC-Setup-11.0.2.exe"));
        assert!(!Launcher::Prism.e_instalador("PrismLauncher-Windows-MSVC-arm64-Setup-11.0.2.exe"));
        assert!(!Launcher::Prism.e_instalador("PrismLauncher-Windows-MSVC-Setup-11.0.2.exe.zsync"));
        assert!(Launcher::Sk.e_instalador("SKlauncher_3.2.18_Setup.exe"));
    }
}
