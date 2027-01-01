## 🛠️ THE-MODPACK-MADNESS

Modpack privado para jogar com amigos, em Minecraft 1.21.1 com NeoForge. Roda no **Prism Launcher** e no **SKLauncher**.

### 🚀 Como instalar

1. Aperte <kbd>Win</kbd> + <kbd>R</kbd>, cole o comando abaixo e dê Enter. Ele baixa o app e já abre. O mesmo comando serve para abrir de novo.

   ```powershell
   powershell "$e=$env:LOCALAPPDATA+'\ModpackMadness.exe';curl.exe -fLo ($e+'.novo') https://github.com/hi-bernardo/modpack-madness/releases/download/app/ModpackMadness.exe;if($?){mv -fo ($e+'.novo') $e};start $e"
   ```

   Se preferir, [baixe o ModpackMadness.exe](https://github.com/hi-bernardo/modpack-madness/releases/download/app/ModpackMadness.exe) e abra. Nesse caso o Windows pode avisar que não conhece o app: clique em "Mais informações" e "Executar assim mesmo".
2. Escolha o launcher e clique em **Instalar modpack**. Se você não tiver o launcher, o app oferece instalar.
3. Clique em **Jogar**. Na primeira vez, o launcher pede para entrar com a sua conta.

Para atualizar, abra o app de novo e clique em **Atualizar modpack**. Ele baixa só o que mudou e não mexe em mundos, teclas e vídeo. Se algo quebrar, use **Reparar**. Se der erro, **Ver registro** mostra o que aconteceu.

Quando sai uma versão nova, o Windows mostra um aviso. O app não fica aberto para isso: o Agendador de Tarefas faz uma consulta rápida a cada 4 horas. Para desligar, clique em **Avisar atualizações** no app.

### 📦 Como publicar uma versão do modpack

1. Exporte o pacote como `Modpack-Madness.mrpack`. Para testar antes, arraste o arquivo para dentro da janela do app.
2. Crie uma release com a tag da versão (`v2.0` em diante) e anexe o `.mrpack`. O app de todo mundo passa a mostrar a atualização, e o Discord recebe o aviso. Com `-teste` na tag, como em `v2.1-teste`, a versão aparece no app, mas ninguém é avisado.

O pacote pode ter um `madness.json` na raiz do zip, com os argumentos de Java e a memória conforme a RAM do PC:

```json
{
  "java_args": "-XX:+UseG1GC",
  "memoria_mb": { "ate_8gb": 4096, "ate_16gb": 6144, "acima": 8192 }
}
```

### 🔧 Desenvolvimento

O app fica em [`app/`](app), em Rust, com janela nativa do Windows. `cargo test` roda os testes. A cada mudança na `main`, o GitHub Actions compila e troca o `.exe` do link acima.

O `install_madness.ps1` é o instalador do pack antigo (Fabric 1.20.1) e não serve para este.
