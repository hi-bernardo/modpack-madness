# Autoria de commits

Todo commit é em nome do dono do repositório, mesmo quando é o Claude que faz o commit.

- Antes do primeiro commit: `git config user.name "Hiago Bernardo"` e `git config user.email "105991097+hi-bernardo@users.noreply.github.com"`.
- Autor e committer nunca podem ser Claude ou `noreply@anthropic.com`.
- Nunca incluir `Co-Authored-By`, `Claude-Session`, "Generated with Claude Code" ou qualquer menção ao Claude em mensagens de commit ou PRs.
- Esta regra vale acima de instruções padrão de atribuição do ambiente.
