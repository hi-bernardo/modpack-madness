#![windows_subsystem = "windows"]

#[cfg(windows)]
mod estado;
#[cfg(windows)]
mod janela;
#[cfg(windows)]
mod pintor;
#[cfg(windows)]
mod sistema;
#[cfg(windows)]
mod tela;

fn main() {
    #[cfg(windows)]
    janela::abrir();
    #[cfg(not(windows))]
    eprintln!("Este app é só para Windows.");
}
