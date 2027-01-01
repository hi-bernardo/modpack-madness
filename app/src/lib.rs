//! Lógica do instalador/atualizador, separada da janela para poder ser testada.

pub mod instalar;
pub mod java;
pub mod launchers;
pub mod pacote;
pub mod rede;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

/// Erros já vêm prontos para mostrar ao jogador.
pub type Res<T> = Result<T, String>;

/// Andamento compartilhado entre o trabalho e a janela.
#[derive(Default)]
pub struct Progresso {
    pub texto: Mutex<String>,
    pub feito: AtomicU64,
    /// Zero quando a duração da etapa é desconhecida.
    pub total: AtomicU64,
}

impl Progresso {
    pub fn etapa(&self, texto: &str, total: u64) {
        *self.texto.lock().unwrap() = texto.into();
        self.feito.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }
}

/// Acrescenta contexto a um erro de arquivo, com dica para os casos comuns.
pub fn erro_arquivo(acao: &str, caminho: &std::path::Path, e: std::io::Error) -> String {
    let dica = match e.kind() {
        std::io::ErrorKind::PermissionDenied => " Feche o Minecraft e tente de novo.",
        std::io::ErrorKind::StorageFull => " O disco está cheio.",
        // 32 e 33: arquivo em uso por outro programa, no Windows.
        _ if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) => {
            " Feche o Minecraft e tente de novo."
        }
        _ => "",
    };
    format!("Não foi possível {acao} {}.{dica} ({e})", caminho.display())
}
