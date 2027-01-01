//! Quando avisar que saiu uma versão nova e como pedir isso ao Windows.

/// Versões de teste não avisam ninguém, como no Discord.
pub fn deve_avisar(instaladas: &[String], publicada: &str, ja_avisada: &str) -> bool {
    // Versão vazia é uma instalação que parou no meio.
    let velha = instaladas.iter().any(|v| !v.is_empty() && v != publicada);
    velha && publicada != ja_avisada && !publicada.contains("-teste")
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Tarefa do Agendador que roda `exe --verificar` a cada 4 horas com o PC ligado.
/// Se passou da hora com o PC desligado, roda ao ligar.
pub fn tarefa(exe: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Avisa quando sai uma versão nova do Modpack Madness.</Description></RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <Repetition><Interval>PT4H</Interval><Duration>P1D</Duration></Repetition>
      <StartBoundary>2027-01-01T10:00:00</StartBoundary>
      <ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>
    <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author"><Exec><Command>"{}"</Command><Arguments>--verificar</Arguments></Exec></Actions>
</Task>"#,
        xml(exe)
    )
}

/// O aviso do Windows. Clicar abre o app pelo endereço `protocolo:`.
pub fn mensagem(tag: &str, protocolo: &str) -> String {
    format!(
        r#"<toast activationType="protocol" launch="{protocolo}:"><visual><binding template="ToastGeneric"><text>Saiu o Modpack Madness {}</text><text>Atualize antes de entrar no servidor. Seus mundos ficam como estão.</text></binding></visual><actions><action content="Abrir o app" activationType="protocol" arguments="{protocolo}:"/></actions></toast>"#,
        xml(tag)
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn avisa_uma_vez_e_so_quem_esta_atrasado() {
        let tem = |v: &str| vec![v.to_string()];
        assert!(deve_avisar(&tem("v2.0"), "v2.1", ""));
        assert!(deve_avisar(&tem("v2.0-teste"), "v2.0", ""));
        assert!(deve_avisar(&["v2.1".into(), "v2.0".into()], "v2.1", "v2.0"));
        assert!(!deve_avisar(&tem("v2.0"), "v2.1", "v2.1"));
        assert!(!deve_avisar(&tem("v2.1"), "v2.1", ""));
        assert!(!deve_avisar(&tem("v2.0"), "v2.1-teste", ""));
        assert!(!deve_avisar(&tem(""), "v2.1", ""));
        assert!(!deve_avisar(&[], "v2.1", ""));
    }

    #[test]
    fn texto_de_fora_nao_vira_marcacao() {
        assert!(tarefa(r"C:\Tom & Jerry\app.exe").contains(r#"<Command>"C:\Tom &amp; Jerry\app.exe"</Command>"#));
        assert!(mensagem("v<2>", "x").contains("Madness v&lt;2&gt;<"));
    }
}
