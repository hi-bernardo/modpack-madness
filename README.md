<div align="center">

# Modpack Madness

**Minecraft 1.21.1 · NeoForge · mais de 200 mods · só para os amigos**

<img src="src/imgs/app.png" width="560" alt="O app Modpack Madness, com a lhama de óculos e o botão Jogar">

</div>

## Instalar

1. Aperte <kbd>Win</kbd> + <kbd>R</kbd>, cole e dê Enter:

```powershell
powershell "cd ~\Downloads;curl.exe -fLO https://github.com/hi-bernardo/modpack-madness/releases/download/app/ModpackMadness.exe;.\ModpackMadness"
```

2. Escolha o **Prism Launcher** ou o **SKLauncher** e clique em **Instalar modpack**.
3. Quando a cabra berrar, clique em **Jogar**.

O app fica na pasta Downloads. Ele instala o que faltar: launcher, Java, NeoForge e mods. Se preferir, [baixe direto](https://github.com/hi-bernardo/modpack-madness/releases/download/app/ModpackMadness.exe); se o Windows estranhar, clique em "Mais informações" e "Executar assim mesmo".

## No dia a dia

| Você quer | No app |
| --- | --- |
| Atualizar | **Atualizar modpack**. Baixa só o que mudou; mundos, teclas e vídeo ficam como estão. |
| Consertar algo quebrado | **Reparar** |
| Saber o que deu errado | **Ver registro** |
| Parar de receber avisos | **Avisar atualizações**, no rodapé |

Quando sai uma versão nova, o Windows avisa. O app não fica aberto para isso.

<details>
<summary><b>Publicar uma versão do modpack</b></summary>

<br>

1. Exporte o pacote como `Modpack-Madness.mrpack`. Para testar antes, arraste o arquivo para a janela do app.
2. Crie uma release com a tag da versão, como `v2.1`, e anexe o arquivo. O app de todo mundo mostra a atualização e o Discord avisa.

Com `-teste` na tag, como em `v2.1-teste`, a versão aparece no app, mas ninguém é avisado.

O pacote pode levar um `madness.json` na raiz do zip, com os argumentos de Java e a memória conforme a RAM do PC:

```json
{
  "java_args": "-XX:+UseG1GC",
  "memoria_mb": { "ate_8gb": 4096, "ate_16gb": 4608, "acima": 4608 }
}
```

</details>

<details>
<summary><b>Mexer no app</b></summary>

<br>

O código fica em [`app/`](app), em Rust, com janela nativa do Windows. `cargo test` roda os testes. A cada mudança na `main`, o GitHub Actions testa, compila e troca o `.exe` do link acima.

O aviso de versão nova é uma tarefa do Agendador do Windows, que faz uma consulta rápida a cada 4 horas e sai.

O `install_madness.ps1` é o instalador do pack antigo (Fabric 1.20.1) e não serve para este.

</details>
