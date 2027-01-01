#![windows_subsystem = "windows"]

#[cfg(windows)]
mod janela;
#[cfg(windows)]
mod sistema;

fn main() {
    #[cfg(windows)]
    janela::abrir();
    #[cfg(not(windows))]
    eprintln!("Este app é só para Windows.");
}
