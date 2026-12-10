# CLAUDE.md: acervo

Biblioteca de jogos para Windows: Steam, Epic, Xbox e cartucho numa estante só, com horas, arte e o botão de jogar.
App em Rust (Tauri 2.13, WebView2) mais um processo de bandeja em Rust puro que conta as horas. Repositório
**público** (MIT), sem cópia de backup em outra conta (decidido ao criar, 09/12/2026).

## Estrutura

- `crates/core` (`acervo_core`): leitura das lojas (`steam.rs`, `epic.rs`, `xbox.rs`, `cartucho.rs`, `others.rs`),
  `library.rs` (lista salva + releitura só do que mudou, por mtime), `db.rs` (SQLite das sessões), `hours.rs`,
  `launch.rs` (o comando do Jogar), `settings.rs`, `paths.rs` (pasta de dados `%USERPROFILE%\.acervo`).
- `crates/app` (`acervo.exe`): janela Tauri sem moldura, comandos para a interface, arte (`art.rs`, protocolo
  `http://art.localhost/<id>/<tipo>`), atualizador (`update.rs`), modo de teste escondido (`testmode.rs`, `cli.rs`).
- `crates/tray` (`acervo-tray.exe`): vigia na bandeja. `SetWinEventHook` de janela em primeiro plano + espera no
  processo; sem varredura periódica.
- `ui/`: HTML/CSS/JS da janela, sem framework (`i18n.js` pt e en). Direção visual em `docs/direcao-visual.md`.
- `tools/`: `build.ps1` (pacote da release + SHA-256), `install.ps1` (instala, atalho, início com o Windows),
  `publicar-versao.ps1` (release no GitHub: **decisão do dono**, agente não roda).

## Regras deste projeto

- **Nunca usar a Web API da Steam nem pedir chave dela.** Descrição dos jogos vem da página pública da loja
  (`store.steampowered.com/api/appdetails`, sem chave), com cache.
- **Nunca vasculhar disco.** Só os arquivos que cada loja mantém; "Outros" só nas pastas que a pessoa escolheu, um
  nível.
- **Cartucho: só leitura.** O Acervo lê `%USERPROFILE%\.cartucho` e nunca escreve lá. Se precisar mudar algo no
  cartucho, dizer ao dono o quê em vez de mexer. Sem cartucho, o filtro some sem erro.
- **Chave do SteamGridDB é de quem usa e fica só em `~/.acervo`**, colada nos Ajustes. Nunca no código, no git ou em teste.
- **Nada pessoal no repositório** (é público): ID e nome da Steam, lista de jogos, caminhos pessoais, monitores, dados do
  cartucho, a chave. Testes com dados inventados. Fotos e prints com arte de jogo ficam fora do git (`.gitignore`
  ignora `*.png`, exceto o ícone). Antes de cada push, passar a lista local de termos privados (fora do git) nos arquivos
  e no histórico.
- **Nada fixo com um usuário**: todo caminho é achado sozinho (registro, pastas conhecidas, `USERPROFILE`).

## Atualizador: uma pasta por versão (não mudar sem ler isto)

Instalação em `%LOCALAPPDATA%\Programs\Acervo\<versão>\`. A atualização baixa o zip da release, confere o SHA-256,
descompacta numa **pasta nova** ao lado, abre a versão nova com `--after-update <pid>` e espera 30 s ela dizer que
abriu; se não abrir, apaga a pasta nova e a velha continua. A nova aponta o atalho do Menu Iniciar e o início com o
Windows para ela; as pastas velhas só são apagadas numa abertura **seguinte**.

Por quê: a primeira versão renomeava o próprio `.exe` para `.old`, punha o novo no lugar e o novo apagava o velho logo
em seguida. O **detector de comportamento de um antivírus acusou `PDM:Trojan.Win32.Generic`** (09/12/2026): é o padrão de vírus que se substitui
e se apaga. Não voltar a renomear, sobrescrever ou apagar o executável que está rodando.

Teste do atualizador: o pacote de teste **tem de ser outro executável** (uma build de verdade com outra versão), nunca
uma cópia byte a byte do que está rodando: programa que grava uma cópia de si mesmo e executa também é padrão de vírus,
e o antivírus apagou a cópia nas duas vezes. Cada teste desses pode abrir aviso do antivírus na tela: avisar antes.

## Como testar sem abrir jogo nenhum

Testes nunca abrem jogo de verdade (isso é com o dono). Tudo roda com pasta de dados isolada (`ACERVO_HOME`) e `ACERVO_NO_TRAY=1`:

- `acervo.exe --plan <arquivo>`: escreve o comando do Jogar de cada jogo, sem abrir nada.
- `acervo.exe --shots <pasta>`: janela fora de todos os monitores, 3440 × 1440 físicos, fotos de Início, página do
  jogo, troca de fundo, biblioteca em cada filtro e Ajustes, na GPU integrada. Relatório em `report.json`.
- `acervo.exe --bench <segundos> --out <pasta>`: mede o fps (só com a RTX livre, `nvidia-smi`).
- `acervo.exe --update` com `ACERVO_UPDATE_FEED=<json local>`: atualização sem janela, para o teste acima.
- `cargo run --release -p acervo_core --example scan`: leitura das lojas com tempos.
- `cargo run --release -p acervo_core --example fakegame -- <segundos>`: "jogo" falso para testar a contagem de horas.
- Variáveis para apontar lojas falsas: `ACERVO_STEAM_DIR`, `ACERVO_EPIC_DIR`, `ACERVO_XBOX_ROOTS`, `ACERVO_CARTUCHO_DIR`.

## Medido (09/12/2026, 139 jogos)

- Biblioteca na tela: 0,75 a 1,6 s depois de abrir (a frio, com pasta isolada).
- Checagem sem mudança: 2 a 5 ms; leitura completa: 139 a 308 ms.
- Vigia parado: 0 ms de CPU em 60 s, 15 MB de memória (3 MB privados); jogo novo reconhecido em ~4 s.
- Interface em 3440 × 1440 na RTX 5070: destaque do Início com 1% mais lento a 2000 fps; rolagem da biblioteca
  mediana 454 fps, 1% mais lento 208 fps.

## Versão

`1.0.0`. A versão mora no `Cargo.toml` da raiz (`[workspace.package]`) e no `crates/app/tauri.conf.json`; os dois
andam juntos com o topo do `CHANGELOG.md`.
