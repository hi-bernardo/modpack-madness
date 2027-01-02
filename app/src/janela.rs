//! Janela, mouse, teclado e o que cada clique faz.

use crate::estado::{arquivo_registro, e_mrpack, foi_cancelado, registrar, Acao, Aviso, Estado};
use crate::pintor::Pintor;
use crate::{notificacao, sistema};
use crate::tela::{Ato, Id, Tela, ALTURA, FUNDO, LARGURA};
use madness::launchers::{Launcher, INSTANCIA};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, ValidateRect};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, ITaskbarList3, TaskbarList, HDROP, TBPF_INDETERMINATE,
    TBPF_NOPROGRESS, TBPF_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const TIMER: usize = 1;
const TITULO: PCWSTR = w!("Modpack Madness");
const CLASSE: PCWSTR = w!("ModpackMadness");
const ESTILO: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0);

struct App {
    janela: HWND,
    pintor: Pintor,
    tela: Tela,
    estado: Estado,
    barra_de_tarefas: Option<ITaskbarList3>,
    ultimo: Instant,
    /// Intervalo atual do timer, em ms. Zero é parado.
    intervalo: u32,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Executa com o App. Devolve `None` se ele já estiver em uso, o que acontece
/// quando um diálogo do Windows repassa mensagens; por isso nada que abra
/// diálogo pode rodar aqui dentro.
fn com<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn erro_fatal(s: &str) {
    registrar(s);
    unsafe { MessageBoxW(None, &HSTRING::from(s), TITULO, MB_ICONERROR) };
}

impl App {
    fn dpi(&self) -> f32 {
        // Sai da largura da janela porque, em tela pequena com escala alta, ela encolhe para caber.
        let mut r = RECT::default();
        let _ = unsafe { GetClientRect(self.janela, &mut r) };
        r.right.max(1) as f32 * 96.0 / LARGURA
    }

    fn ritmo(&mut self, ms: u32) {
        if ms != self.intervalo {
            self.intervalo = ms;
            unsafe {
                if ms == 0 {
                    let _ = KillTimer(self.janela, TIMER);
                } else {
                    SetTimer(self.janela, TIMER, ms, None);
                }
            }
        }
    }

    /// Recolhe resultados, pinta e decide quando é o próximo quadro.
    fn quadro(&mut self) -> Option<Aviso> {
        let aviso = self.estado.recolher();
        if let Some(a) = &aviso {
            self.reagir(a);
        }
        self.mostrar_na_barra_de_tarefas();
        let dt = self.ultimo.elapsed().as_secs_f32();
        self.ultimo = Instant::now();
        let esperando = self.estado.trabalhando || self.estado.consulta.is_none();
        if unsafe { IsIconic(self.janela) }.as_bool() {
            self.ritmo(if esperando { 250 } else { 0 });
            return aviso;
        }
        let dpi = self.dpi();
        let App { pintor, tela, estado, .. } = self;
        let mut seguir = false;
        if let Err(e) = pintor.quadro(dpi, || seguir = tela.pintar(pintor, estado, dt)) {
            registrar(&format!("desenho: {e}"));
        }
        // Sem nada mudando, o timer para e a janela não gasta nada.
        self.ritmo(match (seguir, esperando) {
            (true, _) => 15,
            (_, true) => 100,
            _ => 0,
        });
        aviso
    }

    fn preparar_aviso(&self) {
        if self.estado.tem_modpack() {
            notificacao::preparar(self.estado.app_em_dia());
        }
    }

    fn reagir(&mut self, a: &Aviso) {
        let nome = self.estado.launcher.nome();
        match a {
            Aviso::Consulta(..) => self.preparar_aviso(),
            Aviso::Pacote(Ok(v)) => {
                self.tela.festejar();
                if self.estado.acao() == Acao::Jogar {
                    self.tela.cantar();
                    sistema::tocar_cabra();
                    sistema::piscar(self.janela);
                }
                self.preparar_aviso();
                if v.is_empty() {
                    let m = "O modpack aparece aqui assim que for publicado.";
                    self.tela.avisar(&format!("{nome} instalado"), m, &[("Certo", Ato::Fechar)]);
                }
                if self.estado.consulta.is_none() {
                    self.estado.consultar();
                }
            }
            Aviso::Pacote(Err(e)) if !foi_cancelado(e) => {
                let b: &[(&str, Ato)] = if self.estado.atual().exe.is_none() {
                    &[
                        ("Tentar de novo", Ato::Instalar { reparar: false }),
                        ("Instalar pelo site oficial", Ato::Site),
                        ("Fechar", Ato::Fechar),
                    ]
                } else {
                    &[
                        ("Tentar de novo", Ato::Instalar { reparar: false }),
                        ("Ver registro", Ato::Registro),
                        ("Fechar", Ato::Fechar),
                    ]
                };
                self.tela.avisar("Não deu certo", e, b);
            }
            Aviso::App(Err(e)) if !foi_cancelado(e) => {
                self.tela.avisar("O app não se atualizou", e, &[("Fechar", Ato::Fechar)]);
            }
            _ => {}
        }
    }

    fn mostrar_na_barra_de_tarefas(&self) {
        let Some(b) = &self.barra_de_tarefas else { return };
        unsafe {
            let _ = match (self.estado.trabalhando, self.estado.fracao()) {
                (false, _) => b.SetProgressState(self.janela, TBPF_NOPROGRESS),
                (_, None) => b.SetProgressState(self.janela, TBPF_INDETERMINATE),
                (_, Some(f)) => b
                    .SetProgressState(self.janela, TBPF_NORMAL)
                    .and_then(|_| b.SetProgressValue(self.janela, (f * 1000.0) as u64, 1000)),
            };
        }
    }

    fn sob_o_mouse(&self, l: LPARAM) -> Option<Id> {
        let e = 96.0 / self.dpi();
        let (x, y) = ((l.0 & 0xffff) as i16 as f32 * e, (l.0 >> 16 & 0xffff) as i16 as f32 * e);
        self.tela.areas.iter().rev().find(|(r, _)| r.contem(x, y)).map(|a| a.1)
    }

    fn proximo_foco(&mut self, volta: bool) {
        let ids: Vec<Id> = self.tela.areas.iter().map(|a| a.1).collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        let i = match self.tela.foco.and_then(|f| ids.iter().position(|i| *i == f)) {
            Some(i) => (i + if volta { n - 1 } else { 1 }) % n,
            None => 0,
        };
        self.tela.foco = Some(ids[i]);
    }
}

/// Instala ou repara, cuidando antes do launcher que falta ou está aberto.
fn comecar(reparar: bool, launcher_decidido: bool) {
    let Some((l, tem)) = com(|a| (a.estado.launcher, a.estado.atual().exe.is_some())) else { return };
    let nome = l.nome();
    if !tem && !launcher_decidido {
        com(|a| {
            a.tela.avisar(
                &format!("Falta o {nome}"),
                &format!("Não achei o {nome} neste PC. O app pode baixar do site oficial e instalar para você."),
                &[
                    (&format!("Instalar o {nome}"), Ato::Instalar { reparar }),
                    ("Já tenho, vou mostrar onde está", Ato::EscolherExe),
                    ("Abrir o site oficial", Ato::Site),
                    ("Cancelar", Ato::Fechar),
                ],
            )
        });
        return;
    }
    let aberto = tem && sistema::aberto(l);
    com(|a| {
        if aberto {
            a.tela.avisar(
                &format!("Feche o {nome}"),
                "Com ele aberto, a configuração do modpack pode se perder.",
                &[("Já fechei, continuar", Ato::Instalar { reparar }), ("Cancelar", Ato::Fechar)],
            );
        } else if !a.estado.trabalhando {
            a.estado.instalar(reparar);
        }
    });
}

fn jogar() {
    let Some((janela, l, exe)) = com(|a| (a.janela, a.estado.launcher, a.estado.atual().exe.clone())) else { return };
    let Some(exe) = exe else { return comecar(false, false) };
    let args = if l == Launcher::Prism { format!("--launch {INSTANCIA}") } else { String::new() };
    registrar(&format!("jogar: {} {args}", l.nome()));
    if sistema::abrir(&exe.to_string_lossy(), &args) {
        let _ = unsafe { DestroyWindow(janela) };
    } else {
        com(|a| {
            let m = format!("O Windows não abriu {}.", exe.display());
            a.tela.avisar("Não deu certo", &m, &[
                ("Mostrar onde está o launcher", Ato::EscolherExe),
                ("Fechar", Ato::Fechar),
            ])
        });
    }
}

fn clicar(id: Id) {
    match id {
        Id::Cartao(i) => {
            com(|a| {
                a.estado.launcher = if i == 1 { Launcher::Sk } else { Launcher::Prism };
                a.estado.salvar();
            });
        }
        Id::Pasta => {
            let Some((janela, l)) = com(|a| (a.janela, a.estado.launcher)) else { return };
            let titulo = match l {
                Launcher::Prism => "Pasta de dados do Prism, onde fica a pasta instances",
                Launcher::Sk => "Pasta .minecraft usada pelo SKLauncher",
            };
            if let Some(p) = sistema::escolher_pasta(janela, titulo) {
                com(|a| a.estado.escolher_dados(p));
            }
        }
        Id::Principal => match com(|a| a.estado.acao()) {
            Some(Acao::Jogar) => jogar(),
            Some(Acao::Consultar) => {
                com(|a| a.estado.consultar());
            }
            Some(_) => comecar(false, false),
            None => {}
        },
        Id::Secundario => {
            com(|a| {
                if a.estado.trabalhando {
                    return a.estado.cancelar();
                }
                a.tela.avisar(
                    "Reparar o modpack",
                    "Confere todos os arquivos e volta as configurações dos mods ao padrão do pacote. Mods que você \
                     colocou por conta própria são desativados.\n\nMundos, teclas e vídeo não mudam.",
                    &[("Reparar", Ato::Instalar { reparar: true }), ("Cancelar", Ato::Fechar)],
                )
            });
        }
        Id::App => {
            com(|a| a.estado.atualizar_app());
        }
        Id::Avisar => {
            com(|a| {
                a.estado.avisar = !a.estado.avisar;
                notificacao::ligar(a.estado.avisar, a.estado.app_em_dia());
            });
        }
        Id::Registro => {
            sistema::abrir(&arquivo_registro().to_string_lossy(), "");
        }
        Id::Botao(i) => {
            let ato = com(|a| {
                let ato = a.tela.modal.as_ref().filter(|_| a.tela.modal_aberto)?.botoes.get(i)?.1;
                a.tela.modal_aberto = false;
                a.tela.foco = None;
                Some(ato)
            });
            if let Some(Some(ato)) = ato {
                executar(ato);
            }
        }
    }
}

fn executar(ato: Ato) {
    let Some((janela, l)) = com(|a| (a.janela, a.estado.launcher)) else { return };
    match ato {
        Ato::Fechar => {}
        Ato::Instalar { reparar } => comecar(reparar, true),
        Ato::Site => {
            sistema::abrir(l.site(), "");
        }
        Ato::Registro => clicar(Id::Registro),
        Ato::Sair => {
            let _ = unsafe { DestroyWindow(janela) };
        }
        Ato::EscolherExe => {
            if let Some(p) = sistema::escolher_programa(janela, &format!("Mostre onde está o {}", l.nome())) {
                com(|a| a.estado.escolher_exe(p));
                match com(|a| a.estado.acao()) {
                    Some(Acao::Jogar) => jogar(),
                    Some(Acao::Instalar | Acao::Atualizar) => comecar(false, false),
                    _ => {}
                }
            }
        }
    }
}

fn pulso() {
    // O app novo já está no lugar deste: abre e sai.
    if let Some(Some(Aviso::App(Ok(exe)))) = com(|a| a.quadro()) {
        if let Some(janela) = com(|a| a.janela) {
            unsafe {
                // A trava de app único cai junto com a janela, antes de o novo abrir.
                let _ = ShowWindow(janela, SW_HIDE);
                sistema::abrir(&exe.to_string_lossy(), "--atualizado");
                let _ = DestroyWindow(janela);
            }
        }
    }
}

fn tecla(t: VIRTUAL_KEY) {
    let volta = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
    let alvo = com(|a| match t {
        VK_TAB => {
            a.proximo_foco(volta);
            None
        }
        VK_ESCAPE => {
            a.tela.modal_aberto = false;
            None
        }
        VK_RETURN | VK_SPACE => {
            let padrao = if a.tela.modal_aberto { Id::Botao(0) } else { Id::Principal };
            let id = a.tela.foco.unwrap_or(padrao);
            a.tela.areas.iter().any(|x| x.1 == id).then_some(id)
        }
        _ => None,
    });
    if let Some(Some(id)) = alvo {
        clicar(id);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let acordar = || {
        com(|a| a.ritmo(15));
    };
    match msg {
        WM_TIMER => pulso(),
        WM_PAINT => {
            let _ = ValidateRect(h, None);
            pulso();
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => {
            let id = com(|a| {
                a.tela.sobre = a.sob_o_mouse(l);
                a.tela.sobre
            })
            .flatten();
            let _ = SetCursor(LoadCursorW(None, if id.is_some() { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
            let mut t = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut t);
            acordar();
        }
        WM_MOUSELEAVE => {
            com(|a| (a.tela.sobre, a.tela.apertado) = (None, None));
            acordar();
        }
        WM_SETCURSOR if (l.0 & 0xffff) as u32 == HTCLIENT => return LRESULT(1),
        WM_LBUTTONDOWN => {
            com(|a| {
                a.tela.sobre = a.sob_o_mouse(l);
                a.tela.apertado = a.tela.sobre;
                a.tela.foco = None;
            });
            acordar();
        }
        WM_LBUTTONUP => {
            let id = com(|a| a.tela.apertado.take().filter(|i| a.sob_o_mouse(l) == Some(*i))).flatten();
            if let Some(id) = id {
                clicar(id);
            }
            acordar();
        }
        WM_KEYDOWN => {
            tecla(VIRTUAL_KEY(wp.0 as u16));
            acordar();
        }
        WM_ACTIVATE => {
            let ativa = wp.0 & 0xffff != 0;
            com(|a| {
                // O jogador pode ter instalado um launcher enquanto isso.
                if ativa && !a.estado.trabalhando {
                    a.estado.olhar_pc();
                }
            });
            acordar();
        }
        WM_SIZE => acordar(),
        WM_DROPFILES => {
            let queda = HDROP(wp.0 as _);
            let mut nome = [0u16; 1024];
            let n = DragQueryFileW(queda, 0, Some(&mut nome)) as usize;
            DragFinish(queda);
            let p = PathBuf::from(String::from_utf16_lossy(&nome[..n]));
            com(|a| {
                if !a.estado.trabalhando && e_mrpack(&p) {
                    a.estado.arquivo = Some(p);
                }
            });
            acordar();
        }
        WM_DPICHANGED => {
            let r = &*(l.0 as *const RECT);
            let _ = SetWindowPos(
                h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE,
            );
            acordar();
        }
        WM_CLOSE => {
            let ocupado = com(|a| {
                if a.estado.trabalhando {
                    a.tela.avisar(
                        "Ainda estou instalando",
                        "Se fechar agora, dá para continuar depois de onde parou.",
                        &[("Continuar instalando", Ato::Fechar), ("Fechar mesmo assim", Ato::Sair)],
                    );
                }
                a.estado.trabalhando
            });
            if ocupado != Some(true) {
                let _ = DestroyWindow(h);
            }
            acordar();
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, wp, l),
    }
    LRESULT(0)
}

pub fn abrir() {
    std::panic::set_hook(Box::new(|i| registrar(&format!("PANICO {i}"))));
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    unsafe {
        // Dois apps mexendo na mesma pasta se atrapalhariam.
        let trava = CreateMutexW(None, false, w!("ModpackMadnessApp"));
        if trava.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            if args.iter().any(|a| a.as_os_str() == "--atualizado") {
                // O app antigo está terminando de fechar.
                std::thread::sleep(Duration::from_millis(1500));
            } else {
                if let Ok(outra) = FindWindowW(CLASSE, None) {
                    let _ = ShowWindow(outra, SW_RESTORE);
                    let _ = SetForegroundWindow(outra);
                }
                return;
            }
        }
        registrar(concat!("app ", env!("CARGO_PKG_VERSION"), " aberto"));
        sistema::limpar_app_antigo();
        if let Err(e) = criar(args.into_iter().find(|p| e_mrpack(p))) {
            return erro_fatal(&format!("O app não conseguiu abrir a janela: {e}"));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            DispatchMessageW(&m);
        }
    }
}

unsafe fn criar(arquivo: Option<PathBuf>) -> windows::core::Result<()> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let inst: HINSTANCE = GetModuleHandleW(None)?.into();
    let bgr = (FUNDO & 0xff) << 16 | FUNDO & 0xff00 | FUNDO >> 16;
    let icone = LoadImageW(inst, PCWSTR(1 as _), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE).map(|i| HICON(i.0));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: inst,
        hIcon: icone.unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: CreateSolidBrush(COLORREF(bgr)),
        lpszClassName: CLASSE,
        ..Default::default()
    };
    RegisterClassW(&wc);
    let h = CreateWindowExW(
        WINDOW_EX_STYLE(0), CLASSE, TITULO, ESTILO, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, inst, None,
    )?;
    // Agora que dá para saber o DPI do monitor, acerta o tamanho e centraliza.
    let dpi = GetDpiForWindow(h).max(96);
    let mut area = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))?;
    // 40 é a folga para a barra de título.
    let cabe = ((area.bottom - area.top) as f32 / (ALTURA + 40.0)).min((area.right - area.left) as f32 / LARGURA);
    let px = |v: f32| (v * (dpi as f32 / 96.0).min(cabe)).round() as i32;
    let mut r = RECT { left: 0, top: 0, right: px(LARGURA), bottom: px(ALTURA) };
    AdjustWindowRectExForDpi(&mut r, ESTILO, false, WINDOW_EX_STYLE(0), dpi)?;
    let (larg, alt) = (r.right - r.left, r.bottom - r.top);
    let x = area.left + (area.right - area.left - larg) / 2;
    let y = (area.top + (area.bottom - area.top - alt) / 2).max(area.top);
    SetWindowPos(h, None, x, y, larg, alt, SWP_NOZORDER)?;
    // Barra de título escura. Windows antigos só ignoram.
    let sim = BOOL(1);
    let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &sim as *const _ as _, 4);
    let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, &bgr as *const _ as _, 4);
    DragAcceptFiles(h, true);

    let mut animar = BOOL(1);
    let _ = SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animar as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    let mut estado = Estado::carregar(arquivo);
    estado.consultar();
    let app = App {
        janela: h,
        pintor: Pintor::novo(h)?,
        tela: Tela::nova(animar.as_bool()),
        estado,
        barra_de_tarefas: CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok(),
        ultimo: Instant::now(),
        intervalo: 0,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    com(|a| a.ritmo(15));
    let _ = ShowWindow(h, SW_SHOWNORMAL);
    Ok(())
}
