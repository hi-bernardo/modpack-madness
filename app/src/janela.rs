//! Janela nativa do Windows. O trabalho roda em outra thread e um timer
//! atualiza a tela, então a janela nunca trava.

use crate::sistema::{self, largo};
use madness::instalar::{gravar_arquivo, Manifesto};
use madness::launchers::{Fonte, Launcher, Trabalho, INSTANCIA, MAVEN};
use madness::pacote::{self, Versao};
use madness::rede::Rede;
use madness::{java, Progresso, Res};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::{SS_ICON, SS_NOPREFIX, SS_PATHELLIPSIS, SS_REALSIZECONTROL};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const ID_PRISM: usize = 101;
const ID_SK: usize = 102;
const ID_PASTA: usize = 103;
const ID_PRINCIPAL: usize = 104;
const ID_REPARAR: usize = 105;
const TIMER: usize = 1;
const TITULO: &str = "Modpack Madness";

enum Aviso {
    Consulta(Res<Option<Versao>>),
    Fim(Res<String>),
}

#[derive(PartialEq, Clone, Copy)]
enum Acao {
    Instalar,
    Atualizar,
    Jogar,
    Consultar,
}

struct App {
    janela: HWND,
    prism: HWND,
    sk: HWND,
    pasta: HWND,
    mudar: HWND,
    versoes: HWND,
    barra: HWND,
    estado: HWND,
    principal: HWND,
    reparar: HWND,
    launcher: Launcher,
    /// Pastas escolhidas pelo jogador: Prism e SKLauncher.
    pastas: [Option<PathBuf>; 2],
    consulta: Option<Res<Option<Versao>>>,
    /// Um .mrpack arrastado para o .exe, para testar antes de publicar.
    arquivo: Option<PathBuf>,
    trabalhando: bool,
    girando: bool,
    prog: Arc<Progresso>,
    avisos: Option<Receiver<Aviso>>,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Executa com o App, sem nunca manter o empréstimo durante uma caixa de diálogo.
fn com<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn texto(h: HWND, s: &str) {
    unsafe { SetWindowTextW(h, largo(s).as_ptr()) };
}

fn mensagem(dono: HWND, s: &str, tipo: MESSAGEBOX_STYLE) -> i32 {
    unsafe { MessageBoxW(dono, largo(s).as_ptr(), largo(TITULO).as_ptr(), tipo) }
}

fn arquivo_config() -> PathBuf {
    sistema::pasta("LOCALAPPDATA").join("ModpackMadness").join("config.json")
}

impl App {
    fn dados(&self) -> PathBuf {
        self.pastas[self.launcher as usize].clone().unwrap_or_else(|| sistema::dados_padrao(self.launcher))
    }

    fn instalado(&self) -> Option<Manifesto> {
        Manifesto::ler(&self.launcher.jogo(&self.dados()))
    }

    fn acao(&self) -> Acao {
        let m = self.instalado();
        if self.arquivo.is_some() {
            return if m.is_some() { Acao::Atualizar } else { Acao::Instalar };
        }
        match (&m, &self.consulta) {
            (Some(m), Some(Ok(Some(v)))) if m.versao != v.tag => Acao::Atualizar,
            (Some(m), _) if !m.versao.is_empty() => Acao::Jogar,
            (None, Some(Ok(Some(_)))) => Acao::Instalar,
            _ => Acao::Consultar,
        }
    }

    fn redesenhar(&self) {
        texto(self.pasta, &self.dados().to_string_lossy());
        let disponivel = match (&self.arquivo, &self.consulta) {
            (Some(a), _) => format!("arquivo {}", a.file_name().unwrap_or_default().to_string_lossy()),
            (_, None) => "consultando…".into(),
            (_, Some(Ok(Some(v)))) => v.tag.clone(),
            (_, Some(Ok(None))) => "ainda não publicada".into(),
            (_, Some(Err(_))) => "sem conexão".into(),
        };
        let instalada = match self.instalado() {
            None => "nenhuma".into(),
            Some(m) if m.versao.is_empty() => "incompleta".into(),
            Some(m) => m.versao,
        };
        texto(self.versoes, &format!("Instalada: {instalada}     Disponível: {disponivel}"));
        let acao = self.acao();
        texto(
            self.principal,
            match acao {
                Acao::Instalar => "Instalar",
                Acao::Atualizar => "Atualizar",
                Acao::Jogar => "Jogar",
                Acao::Consultar => "Verificar de novo",
            },
        );
        let tem_pacote = self.arquivo.is_some() || matches!(self.consulta, Some(Ok(Some(_))));
        let parado = !self.trabalhando;
        unsafe {
            for h in [self.prism, self.sk, self.mudar] {
                EnableWindow(h, parado.into());
            }
            EnableWindow(self.principal, (parado && (self.consulta.is_some() || acao != Acao::Consultar)).into());
            EnableWindow(self.reparar, (parado && tem_pacote && self.instalado().is_some()).into());
        }
        if parado {
            texto(
                self.estado,
                match (acao, &self.consulta) {
                    (Acao::Jogar, Some(Ok(_))) => "Tudo certo. Bom jogo!",
                    (Acao::Jogar, Some(Err(_))) => "Sem conexão para ver atualizações, mas dá para jogar.",
                    (Acao::Atualizar, _) => "Tem atualização. Mundos, teclas e vídeo ficam como estão.",
                    (Acao::Instalar, _) => "Pronto para instalar.",
                    (_, Some(Ok(None))) => "O pacote novo ainda não foi publicado.",
                    (_, Some(Err(e))) => e,
                    _ => "",
                },
            );
        }
    }

    fn barra(&mut self, girar: bool, milesimos: usize) {
        unsafe {
            if girar != self.girando {
                let estilo = GetWindowLongPtrW(self.barra, GWL_STYLE);
                let m = PBS_MARQUEE as isize;
                SetWindowLongPtrW(self.barra, GWL_STYLE, if girar { estilo | m } else { estilo & !m });
                SendMessageW(self.barra, PBM_SETMARQUEE, girar.into(), 30);
                self.girando = girar;
            }
            if !girar {
                SendMessageW(self.barra, PBM_SETPOS, milesimos, 0);
            }
        }
    }

    fn consultar(&mut self) {
        self.consulta = None;
        let (tx, rx) = channel();
        self.avisos = Some(rx);
        std::thread::spawn(move || {
            let r = Rede::nova().and_then(|rede| pacote::mais_nova(&rede, pacote::API));
            let _ = tx.send(Aviso::Consulta(r));
        });
        self.redesenhar();
    }

    fn trabalhar(&mut self, reparar: bool) {
        let versao = match &self.consulta {
            Some(Ok(Some(v))) => Some(v.clone()),
            _ => None,
        };
        let (arquivo, launcher, dados) = (self.arquivo.clone(), self.launcher, self.dados());
        let prog = Arc::new(Progresso::default());
        self.prog = prog.clone();
        self.trabalhando = true;
        let (tx, rx) = channel();
        self.avisos = Some(rx);
        std::thread::spawn(move || {
            let r = Rede::nova().and_then(|rede| {
                let fonte = match (&arquivo, &versao) {
                    (Some(a), _) => Fonte::Arquivo(a),
                    (None, Some(v)) => Fonte::Publicada(v),
                    _ => return Err("Nenhum pacote disponível.".into()),
                };
                Trabalho {
                    rede: &rede,
                    launcher,
                    dados: &dados,
                    local: &sistema::pasta("LOCALAPPDATA"),
                    ram_mb: sistema::ram_mb(),
                    reparar,
                    prog: &prog,
                    api_java: java::API,
                    maven: MAVEN,
                }
                .executar(fonte)
            });
            let _ = tx.send(Aviso::Fim(r));
        });
        self.redesenhar();
    }

    /// Chamado pelo timer. Devolve um erro para mostrar, se houver.
    fn tique(&mut self) -> Option<String> {
        if self.trabalhando {
            let (feito, total) = (self.prog.feito.load(Relaxed), self.prog.total.load(Relaxed));
            let mut t = self.prog.texto.lock().unwrap().clone();
            if total > 1_048_576 {
                t += &format!("  {} de {} MB", feito / 1_048_576, total / 1_048_576);
            }
            texto(self.estado, &t);
            self.barra(total == 0, (feito * 1000).checked_div(total).unwrap_or(0).min(1000) as usize);
        }
        let aviso = self.avisos.as_ref()?.try_recv().ok()?;
        self.avisos = None;
        let mut erro = None;
        match aviso {
            Aviso::Consulta(r) => self.consulta = Some(r),
            Aviso::Fim(r) => {
                self.trabalhando = false;
                let ok = r.is_ok();
                self.barra(false, if ok { 1000 } else { 0 });
                match r {
                    Ok(_) => self.arquivo = None,
                    Err(e) => erro = Some(e),
                }
                // Com um arquivo arrastado dá para instalar antes de a consulta terminar.
                if self.consulta.is_none() {
                    self.consultar();
                }
            }
        }
        self.redesenhar();
        erro
    }

    fn salvar_config(&self) {
        let p = |i: usize| self.pastas[i].as_ref().map(|p| p.to_string_lossy().into_owned());
        let sk = self.launcher == Launcher::Sk;
        let v = json!({"launcher": if sk { "sk" } else { "prism" }, "prism": p(0), "sk": p(1)});
        let _ = gravar_arquivo(&arquivo_config(), v.to_string().as_bytes());
    }
}

/// Instala ou repara, pedindo antes para fechar o launcher.
fn comecar(reparar: bool) {
    let Some((janela, launcher)) = com(|a| (a.janela, a.launcher)) else { return };
    while sistema::aberto(launcher) {
        let m = format!("Feche o {} antes de continuar.", launcher.nome());
        if mensagem(janela, &m, MB_RETRYCANCEL | MB_ICONWARNING) != IDRETRY {
            return;
        }
    }
    com(|a| a.trabalhar(reparar));
}

fn jogar() {
    let Some((janela, l, dados)) = com(|a| (a.janela, a.launcher, a.dados())) else { return };
    match sistema::executavel(l, &dados) {
        Some(exe) => {
            let args = if l == Launcher::Prism { format!("--launch {INSTANCIA}") } else { String::new() };
            if sistema::abrir(&exe.to_string_lossy(), &args) {
                unsafe { DestroyWindow(janela) };
            } else {
                mensagem(janela, &format!("Não consegui abrir {}.", exe.display()), MB_ICONERROR);
            }
        }
        None => {
            let m = format!(
                "O pacote está instalado, mas não achei o {0} neste PC.\n\nAbra o {0} você mesmo e escolha \"{TITULO}\".",
                l.nome()
            );
            mensagem(janela, &m, MB_ICONINFORMATION);
        }
    }
}

fn clicou(id: usize) {
    match id {
        ID_PRISM | ID_SK => {
            com(|a| {
                a.launcher = if id == ID_SK { Launcher::Sk } else { Launcher::Prism };
                a.salvar_config();
                a.redesenhar();
            });
        }
        ID_PASTA => {
            let Some((janela, l)) = com(|a| (a.janela, a.launcher)) else { return };
            let titulo = match l {
                Launcher::Prism => "Pasta de dados do Prism (onde fica a pasta \"instances\")",
                Launcher::Sk => "Pasta .minecraft usada pelo SKLauncher",
            };
            if let Some(p) = escolher_pasta(janela, titulo) {
                com(|a| {
                    a.pastas[l as usize] = Some(p);
                    a.salvar_config();
                    a.redesenhar();
                });
            }
        }
        ID_PRINCIPAL => match com(|a| a.acao()) {
            Some(Acao::Jogar) => jogar(),
            Some(Acao::Consultar) => {
                com(|a| a.consultar());
            }
            Some(_) => comecar(false),
            None => {}
        },
        ID_REPARAR => {
            let Some(janela) = com(|a| a.janela) else { return };
            let m = "Reparar confere todos os arquivos e volta as configurações dos mods ao padrão do pacote. \
                     Mods que você colocou por conta própria são desativados.\n\n\
                     Mundos, teclas e vídeo não mudam. Continuar?";
            if mensagem(janela, m, MB_YESNO | MB_ICONQUESTION) == IDYES {
                comecar(true);
            }
        }
        _ => {}
    }
}

fn escolher_pasta(dono: HWND, titulo: &str) -> Option<PathBuf> {
    let titulo = largo(titulo);
    unsafe {
        let mut b: BROWSEINFOW = std::mem::zeroed();
        b.hwndOwner = dono;
        b.lpszTitle = titulo.as_ptr();
        b.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let lista = SHBrowseForFolderW(&b);
        if lista.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(lista, buf.as_mut_ptr());
        CoTaskMemFree(lista as _);
        let fim = buf.iter().position(|c| *c == 0)?;
        (ok != 0 && fim > 0).then(|| String::from_utf16_lossy(&buf[..fim]).into())
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if (w >> 16) as u32 == BN_CLICKED => {
            clicou(w & 0xffff);
            0
        }
        WM_TIMER => {
            if let Some(Some(e)) = com(|a| a.tique()) {
                mensagem(h, &e, MB_ICONERROR);
            }
            0
        }
        WM_CTLCOLORSTATIC => GetSysColorBrush(COLOR_WINDOW) as LRESULT,
        WM_CLOSE => {
            let m = "A instalação ainda não terminou. Fechar mesmo assim?\n\nDá para continuar depois.";
            let ocupado = com(|a| a.trabalhando) == Some(true);
            if !ocupado || mensagem(h, m, MB_YESNO | MB_ICONWARNING) == IDYES {
                DestroyWindow(h);
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

pub fn abrir() {
    let config: Value =
        std::fs::read(arquivo_config()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let pastas = ["prism", "sk"].map(|k| config[k].as_str().map(PathBuf::from));
    let launcher = match config["launcher"].as_str() {
        Some("sk") => Launcher::Sk,
        Some(_) => Launcher::Prism,
        None if sistema::executavel(Launcher::Prism, Path::new("")).is_none()
            && !sistema::dados_padrao(Launcher::Prism).is_dir()
            && sistema::executavel(Launcher::Sk, Path::new("")).is_some() =>
        {
            Launcher::Sk
        }
        None => Launcher::Prism,
    };
    let arquivo = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mrpack")) && p.is_file());

    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
        });
        let inst = GetModuleHandleW(null());
        let tela = GetDC(null_mut());
        let dpi = GetDeviceCaps(tela, LOGPIXELSX as i32);
        ReleaseDC(null_mut(), tela);
        let px = |v: i32| v * dpi / 96;

        let classe = largo("ModpackMadness");
        let icone = |lado| LoadImageW(inst, 1 as _, IMAGE_ICON, lado, lado, LR_DEFAULTCOLOR) as HICON;
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: icone(px(32)),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            lpszMenuName: null(),
            lpszClassName: classe.as_ptr(),
        };
        RegisterClassW(&wc);
        let estilo = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut r = RECT { left: 0, top: 0, right: px(440), bottom: px(296) };
        AdjustWindowRect(&mut r, estilo, 0);
        let (larg, alt) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - larg) / 2, (GetSystemMetrics(SM_CYSCREEN) - alt) / 2);
        let titulo = largo(TITULO);
        let janela = CreateWindowExW(
            0, classe.as_ptr(), titulo.as_ptr(), estilo, x, y, larg, alt, null_mut(), null_mut(), inst, null(),
        );

        let face = largo("Segoe UI");
        let fonte = |tam: i32, peso: i32| {
            CreateFontW(-px(tam), 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr())
        };
        let (normal, grande) = (fonte(14, 400), fonte(24, 600));
        let criar = |classe: &str, s: &str, estilo: u32, (x, y, l, a): (i32, i32, i32, i32), id: usize, f: HFONT| {
            let h = CreateWindowExW(
                0, largo(classe).as_ptr(), largo(s).as_ptr(), WS_CHILD | WS_VISIBLE | estilo,
                px(x), px(y), px(l), px(a), janela, id as _, inst, null(),
            );
            SendMessageW(h, WM_SETFONT, f as usize, 1);
            h
        };
        let rotulo = SS_NOPREFIX;
        let botao = WS_TABSTOP;
        let logo = criar("STATIC", "", SS_ICON | SS_REALSIZECONTROL, (20, 16, 48, 48), 0, normal);
        SendMessageW(logo, STM_SETICON, icone(px(48)) as usize, 0);
        criar("STATIC", TITULO, rotulo, (80, 24, 340, 34), 0, grande);
        let app = App {
            janela,
            prism: criar("BUTTON", "Prism Launcher", botao | WS_GROUP | BS_AUTORADIOBUTTON as u32, (20, 80, 140, 24), ID_PRISM, normal),
            sk: criar("BUTTON", "SKLauncher", BS_AUTORADIOBUTTON as u32, (170, 80, 120, 24), ID_SK, normal),
            mudar: criar("BUTTON", "Mudar pasta…", botao | WS_GROUP, (310, 78, 110, 28), ID_PASTA, normal),
            pasta: criar("STATIC", "", rotulo | SS_PATHELLIPSIS, (20, 112, 400, 20), 0, normal),
            versoes: criar("STATIC", "", rotulo, (20, 144, 400, 20), 0, normal),
            barra: criar("msctls_progress32", "", 0, (20, 172, 400, 12), 0, normal),
            estado: criar("STATIC", "", rotulo, (20, 192, 400, 40), 0, normal),
            principal: criar("BUTTON", "", botao | BS_DEFPUSHBUTTON as u32, (20, 244, 280, 36), ID_PRINCIPAL, normal),
            reparar: criar("BUTTON", "Reparar", botao, (310, 244, 110, 36), ID_REPARAR, normal),
            launcher,
            pastas,
            consulta: None,
            arquivo,
            trabalhando: false,
            girando: false,
            prog: Arc::default(),
            avisos: None,
        };
        SendMessageW(app.barra, PBM_SETRANGE32, 0, 1000);
        SendMessageW(if launcher == Launcher::Sk { app.sk } else { app.prism }, BM_SETCHECK, BST_CHECKED as usize, 0);
        APP.with(|a| *a.borrow_mut() = Some(app));
        com(|a| a.consultar());
        SetTimer(janela, TIMER, 100, None);
        ShowWindow(janela, SW_SHOWNORMAL);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(janela, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
