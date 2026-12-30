# CLAUDE.md: acervo

Biblioteca de jogos para Windows: Steam, Epic, Xbox e cartucho numa estante só, com horas, arte e o botão de jogar.
App em Rust com janela nativa (Windows.UI.Composition e Direct2D, sem WebView, desde a 2.0.0) mais um processo de
bandeja em Rust puro que conta as horas. Repositório
**público** (MIT), sem cópia de backup em outra conta (decidido ao criar, 09/12/2026).

## Estrutura

- `crates/core` (`acervo_core`): leitura das lojas (`steam.rs`, `epic.rs`, `xbox.rs`, `cartucho.rs`, `others.rs`),
  `library.rs` (lista salva + releitura só do que mudou, por mtime), `db.rs` (SQLite: sessões, favorito, oculto,
  coleções; a coluna `hidden` entra sozinha num banco antigo), `hours.rs`,
  `manual.rs` (jogos adicionados à mão: `manual.json` na pasta de dados, id `manual:<hash do exe>`, que volta igual se o mesmo exe for adicionado de novo; `args` é a linha de argumentos como foi digitada, separada por `split_args`; com `"store": "claude"` a entrada vira a loja **Claude Code** (`Source::Claude`), para os jogos que o Claude Code criou: sem SteamGridDB, nota nem HowLongToBeat automáticos; quem adiciona é o `_organizacao\add-game-to-acervo.py` da pasta raiz), `launch.rs` (o comando do Jogar), `settings.rs`, `paths.rs` (pasta de dados `%USERPROFILE%\.acervo`).
- `crates/app-native` (`acervo-native.exe`, que vai no pacote como `acervo.exe`): **a janela da release desde a
  2.0.0**. Seção "Interface nativa" abaixo.
- `crates/app` (`acervo.exe` da 1.x): a janela antiga, Tauri com WebView2 e a página em `ui/`. Não vai mais na
  release, mas fica: a nativa compila os módulos de `crates/app/src` e lê os textos de `ui/i18n.js`. Comandos para a interface, arte (`art.rs`, protocolo
  `http://art.localhost/<id>/<tipo>`), atualizador (`update.rs`), modo de teste escondido (`testmode.rs`, `cli.rs`).
- `crates/tray` (`acervo-tray.exe`): vigia na bandeja. `SetWinEventHook` de janela em primeiro plano + espera no
  processo; sem varredura periódica.
- Canal do Leme (2.4.0): `crates/tray/src/panel.rs` serve `\\.\pipe\Acervo.Panel.<sessão>` no vigia (que está sempre
  aberto): últimos jogos com capa, o que está aberto e `play` de um jogo da estante. Contrato em
  `leme/docs/contrato-dos-apps.md`; a ordem da capa repete a do `resolve_in` do `art.rs`, mudar as duas juntas.
  `ACERVO_PANEL_PIPE` troca o nome no teste. Não é o `Acervo.Bar`, que é da barra da ilha.
- Fps dos jogos (2.2.0): `crates/tray/src/fps.rs` abre uma sessão de rastreio do Windows (ETW, tempo real, nome
  `Acervo FPS<sufixo>`) só enquanto há jogo aberto e conta os eventos de Present dos processos do jogo: DXGI (evento 42)
  e o kernel gráfico (palavra-chave Present: 184, 168, 252, 166, 215, 171), cada tipo à parte, e vale o tipo que contou
  mais quadros. Nada entra no jogo e nada roda no kernel (é consumidor em modo usuário, como o PresentMon). Os tempos
  vão para um histograma de 0,05 ms (`crates/core/src/fps.rs`: média e 1% mais lento pelo percentil 99 do tempo de
  quadro; intervalo acima de 250 ms é pausa e fica fora); o vigia grava na tabela `fps` (uma linha por sessão) a cada
  minuto e no fim. A página do jogo mostra a média ponderada pelo tempo das sessões de 10 s ou mais, o 1% mais lento
  e a última sessão. **O Windows só deixa abrir a sessão para administrador ou membro de "Usuários de log de
  desempenho"** (S-1-5-32-559): sem isso o `StartTrace` dá acesso negado, o vigia anota no log uma vez e segue só com
  as horas. Ajustes, "Fps dos jogos": `fps::access()` lê o token (e os grupos salvos, para o "saia e entre na conta") e
  o Permitir roda `net localgroup` como administrador pelo `ShellExecuteEx` "runas" (o Windows pergunta; num teste com
  `ACERVO_HOME` o botão não faz nada). Pesquisa em `docs/pesquisa-medir-fps.md`.
- Artes próprias (qualquer jogo, pelo botão Artes; no jogo à mão, pelo Editar): `art.rs` copia a imagem escolhida para `art/<id>/own-<tipo>.<ext>`, que vem
  antes de tudo no `resolve` (só um fundo escolhido depois em Trocar fundo passa na frente; salvar um fundo próprio
  limpa essa escolha). A página nunca manda caminho: o diálogo de arquivo devolve um token (`AppState::picked`), e a
  prévia sai por `http://art.localhost/_pick/<token>`. Jogo à mão sem ícone próprio: o trabalhador de arte lê o ícone do
  exe (`exe_icon`, `PrivateExtractIconsW` a 256 px, sem abrir o programa) e grava `exe-icon.png`, que vem depois do
  ícone próprio e antes do SteamGridDB; trocar o exe apaga esse arquivo.
- SteamGridDB dentro do app (2.1.0): "Do SteamGridDB" em cada arte da janela Artes abre o seletor (`Body::Sgdb` em
  `sheets.rs`, comandos `sgdb_art`, `sgdb_pick` e `sgdb_search`): 24 por página (`page`/`limit` da API v2), miniaturas
  baixadas 6 por vez em `art/_sgdb/<jogo do SteamGridDB>/` (pasta apagada a cada início) e servidas como opções
  (`http://art.localhost/_sgdb/opt/<n>`). Clicar baixa a imagem inteira e devolve um token como o diálogo de arquivo,
  então ela só vira `own-<tipo>` ao salvar. "Não é esse jogo?" procura pelo nome (`/search/autocomplete`); num jogo da
  biblioteca, escolher guarda o id em `tried.sgdb_id` (`set_sgdb_id`), apaga os `sgdb-*` e os fundos baixados do jogo
  errado (menos o fundo escolhido) e põe o jogo na fila do trabalhador. Ajuste `sgdbPrefer` (tipos): no `resolve`, o
  `sgdb-<tipo>` passa a vir logo depois do próprio (o fundo escolhido e a arte própria continuam na frente), e o
  trabalhador busca esses tipos mesmo com a arte da loja presente; mudar o ajuste zera a espera de 7 dias do SteamGridDB.
  Escolha automática (2.2.2): `sgdb_ranked` ordena pelo tamanho até um teto por tipo (`rank`: fundo 3840 × 1240, capa
  600 × 900, logo 4 Mpx, ícone 1024 × 1024) e, no mesmo tamanho, pela ordem do site (votos); o trabalhador e as
  opções de Trocar fundo usam essa ordem, o seletor continua na ordem do site. Medido em 11/12/2026 numa cópia dos
  dados: 9 de 19 fundos automáticos estavam em 1920 × 620 com 3840 × 1240 disponível. O `tried.sgdb_sized` marca o
  jogo já conferido: na primeira passada, cada `sgdb-<tipo>` menor que o melhor do site é baixado de novo
  (`download_sgdb` apaga o arquivo velho de outra extensão). `own-*` nunca é tocado.
  O teste do `--shots` (`sgdb` no relatório) só fala com o site se a pasta de teste tiver uma chave; sem ela, fotografa
  o aviso de colar a chave.
- Tempo para zerar e nota (`ratings.rs`): HowLongToBeat (busca interna do site, `/api/search/site` com o token de
  `/init` e `Referer`/`Origin` do site; num 404 acha o caminho novo no JavaScript do site e guarda em
  `hltb-path.txt`) e nota do Metacritic (campo `metacritic` do `appdetails` da Steam, senão a busca do
  `backend.metacritic.com`). Nenhum dos dois tem API oficial: pesquisa e riscos em `docs/pesquisa-hltb-e-metacritic.md`.
  Um jogo a cada ~1,5 s em segundo plano, guardado em `art/<jogo>/ratings.json`, de novo só após 60 dias (14 se o
  site não conhecia); 429 para aquele site até o próximo início. Nome só conta se bater exato (sem símbolos e
  palavras de edição). Não roda em modo de teste; o teste ao vivo é `cargo test -p acervo -- --ignored live`.
- Fechar ao jogar (`autoclose.rs`, ajuste `closeOnPlay`, ligado por padrão): depois do Jogar a janela olha o
  `live.json` a cada 0,5 s até o vigia listar o jogo (e o mutex do vigia existir), avisa a página (`closing`, que salva
  o que estava esperando e chama `close_app`; sem resposta em 3 s fecha mesmo assim), salva tamanho e ajustes e
  encerra o processo, levando o WebView2 junto. Sem o jogo em 2 min (`ACERVO_LAUNCH_WAIT` encurta no teste) ou com o
  lançamento falhando, a janela fica e a página mostra o motivo (`launch-timeout`). "A loja aceitou o pedido" não fecha
  nada: o Steam aceita o link e depois pode ficar atualizando. O vigia não mudou.
- `crates/app/src/island.rs`: o canal com a ilha (pipe `\\.\pipe\Acervo.Bar`), que vira a fileira de jogos recentes
  quando a pílula dela está em cima da barra do topo. Contrato em `docs/canal-da-ilha.md`; mudar o formato quebra o
  módulo `acervo` da ilha (`ilha/src/Ilha/Modulos/Acervo/`): mudar os dois juntos.
- `ui/`: HTML/CSS/JS da janela, sem framework (`i18n.js` pt e en). Direção visual em `docs/direcao-visual.md`.
- `tools/`: `build.ps1` (pacote da release + SHA-256), `install.ps1` (instala, atalho, início com o Windows),
  `publicar-versao.ps1` (release no GitHub: **decisão do dono**, agente não roda).
- **Desktop Glow** (setup 1.6.0 em diante): o `desktop-glow` pega o Acervo pelo `publicar-versao.ps1 -SoGerar <pasta>`,
  que só gera o zip da release, compilado do último commit (`git archive HEAD`, cargo com metade dos núcleos e o
  `target` guardado na pasta), sem falar com o GitHub. O setup copia ele mesmo os dois exes para a mesma pasta e
  grava o mesmo atalho e o mesmo Run que o `install.ps1`, e abre o Acervo no fim: testado em 10/12/2026 com o antivírus
  daqui, sem acusação (detalhe no `CLAUDE.md` do `desktop-glow`). Os parâmetros `-Root`, `-ShortcutDir`, `-RunKey`,
  `-Settings` e `-NoTray` do `install.ps1` ficam como saída se um dia o antivírus passar a acusar o setup (aí ele
  instala por esse script). Mudar o nome do atalho, do Run (`Acervo`, valor `"<pasta>\acervo-tray.exe"`), a pasta
  `Programs\Acervo\<versão>` ou o que vai no zip quebra o setup calado: mudar lá junto.

## Interface nativa (a janela da release desde a 2.0.0)

`crates/app-native`, pedida em 11/12/2026 e aprovada pelo dono no mesmo dia, depois de usar: a mesma interface da 1.7.0
sem WebView2, em Windows.UI.Composition com Direct2D/DirectWrite num dispositivo WARP (`ACERVO_RENDER=gpu` desenha na
placa, só para comparar: o driver da NVIDIA custa ~60 a 90 MB a mais). O `build.ps1` compila ela e põe no zip com o
nome `acervo.exe`, então atalho, Run, vigia (`acervo-tray` abre o `acervo.exe` da própria pasta), `install.ps1`,
atualizador e Desktop Glow (`publicar-versao.ps1 -SoGerar`) não mudaram. O `install.ps1` lê a versão dos metadados do
exe: o `build.rs` da nativa gera o bloco de versão a partir do `Cargo.toml`.

- Os módulos de `crates/app/src` (comandos, estado, arte, ilha, atualizador, fechar ao jogar...) entram sem cópia, por
  `#[path]`; o `tauri` que eles pedem é o `shim/` (um substituto pequeno com o mesmo nome). Mudar algo neles muda as
  duas versões: os testes das duas têm de passar.
- Mesmos dados e formato da 1.x (`ACERVO_HOME` ou `~/.acervo`).
- Com `ACERVO_HOME` definido, não liga o vigia nem mexe no início com o Windows.
- Abertura (2.2.1): uma thread lê os dados, monta a estante e decodifica o fundo do destaque no tamanho da janela
  enquanto a janela, o compositor e o Direct2D são criados (`main.rs`, `load`); o fundo pronto entra no cache das
  imagens com a mesma chave que o Início pede, então a primeira tela já sai com ele. A arte de cada jogo é resolvida
  lendo a pasta dele uma vez só (`art.rs`, `Listing`, e `art::batch` guarda o que cada arquivo é durante a estante
  inteira), e o redimensionamento das imagens é o `fast_image_resize` (bilinear, SIMD; o do crate `image` levava 85 ms
  para um fundo a 3440 × 1440). `--startup <arquivo>` abre escondido, grava o tempo de cada passo contado desde a
  criação do processo e sai. Medido em 11/12/2026 (133 jogos, pasta de teste, 3440 × 1440): primeira tela em 83 a
  86 ms, contra 270 a 315 ms antes (e 430 a 600 ms com o disco frio).
- Testes: `--shots` (as mesmas fotos da 1.x, mais cliques e teclas de verdade na janela escondida, `clicks` no
  relatório), `--bench` (Início, biblioteca e `wheel`: dentes da roda postados de verdade a cada 60 ms, com
  `pauseTicks`, os quadros em que a página fica parada no meio da rolagem), `--play-test`, `--plan`, `--update`.
- Paridade com a 1.7.0 item por item em `docs/paridade-nativa.md`; pesquisa e medições em
  `docs/pesquisa-interface-nativa.md`.
- Medido em 11/12/2026 (133 jogos, 3440 × 1440): ~105 MB no Início e 138 a 150 MB depois de rolar a biblioteca
  inteira (picos de menos de meio segundo a 160 a 186 MB ao decodificar um fundo 4K), contra 71 MB + 540 a 1070 MB de
  WebView2 da 1.7.0; 252 fps (o ritmo do monitor), 1% mais lento ~130 fps.
- Armadilhas:
  - Rolagem é uma mola por tempo real (`Scroll::step`), nunca fração fixa por quadro: a fração por quadro andava 4
    vezes mais rápido a 250 Hz e dava trancos entre os dentes da roda (o dono reclamou; medido antes 74 quadros
    parados e passos de 28 px, depois 1 a 4 e ~7 px). Só um tique de animação na fila por vez (`TICK_PENDING`).
  - Superfície em pixels com o pincel encolhido por `1/escala` (sem isso, escala do Windows acima de 100% amplia tudo
    duas vezes).
  - Chamada que chega durante um laço de mensagens aninhado (a foto) volta para a fila e só é re-postada quando o app
    termina, senão o laço gira nela para sempre.
  - Os ajustes são salvos numa thread só, em ordem, e só a resposta ao último salvamento substitui o que está na
    tela: salvos em threads soltas, dois cliques rápidos terminavam fora de ordem e o mais velho desfazia o mais novo.
  - Repintar uma janela (sheet) durante o deslize de entrada para a animação de posição antes: senão ela termina na
    posição do conteúdo antigo. A foto da janela escondida pode sair com um quadro de antes de uma mudança de menos de
    um segundo; o teste espera antes de fotografar.
  - **HDR:** numa tela com HDR ligado o Windows mistura as camadas da composição em luz linear, não em sRGB como o
    Direct2D (e o navegador da 1.x) desenha. Sombra preta quase não muda, mas brilho colorido semitransparente sobre
    fundo escuro fica umas 3 vezes mais forte (foi o brilho estourado do Jogar). `gfx::monitor_hdr` lê o espaço de cor
    da saída pelo DXGI (BT.2020 com PQ = HDR) no início, ao trocar de monitor e no `WM_DISPLAYCHANGE`; com HDR, o
    `soft_shadow_color` eleva o alfa do brilho a 2,2, o que sobre fundo escuro devolve a mistura em sRGB.
    `ACERVO_LINEAR_BLEND=1` força esse caminho no teste.
  - Ao sair, o app e o alvo da janela são soltos antes e a fila do despachante nunca (soltar ela com o compositor vivo
    termina o processo com 0xC000000D).

## Regras deste projeto

- **Nunca usar a Web API da Steam nem pedir chave dela.** Descrição dos jogos vem da página pública da loja
  (`store.steampowered.com/api/appdetails`, sem chave), com cache.
  O gênero (filtro da biblioteca, só jogos da Steam) vem do mesmo lugar (`filters=genres`), um jogo por vez a cada
  1,2 s em segundo plano, guardado em `art/<jogo>/genres-<idioma>.json`; trocar o idioma pede de novo devagar.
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

## Atualizador: assistido (não mudar sem ler isto)

Instalação em `%LOCALAPPDATA%\Programs\Acervo\<versão>\`, sempre pelo `install.ps1`. O botão dos Ajustes procura a
release, baixa o zip, confere o SHA-256 e que ele traz `acervo.exe`, `acervo-tray.exe` e `install.ps1`, grava em
Downloads e mostra o arquivo no Explorador. A pessoa descompacta e roda o `install.ps1` de dentro: ele fecha o Acervo
e o vigia, instala a pasta da versão nova, aponta atalho e início com o Windows para ela e apaga a pasta velha. O
Acervo **nunca descompacta nem abre um exe** sozinho.

Por quê (testado em 09/12/2026 com o detector de comportamento de um antivírus, que acusou `PDM:Trojan.Win32.Generic`
em todas as tentativas automáticas):
- renomear o próprio exe para `.old`, pôr o novo no lugar e apagar o velho: acusado;
- abrir a versão nova descompactada numa pasta ao lado, mesmo sendo outra build de verdade e com janela: acusado;
- só descompactar e deixar a pessoa abrir pelo Menu Iniciar: a descompactação passa, mas o exe é acusado ao abrir,
  quem quer que abra. O antivírus marca o exe pela origem (criado por programa sem assinatura).
- os mesmos arquivos descompactados pelo Explorador e copiados pelo PowerShell (`install.ps1`) rodam sem aviso.

A volta automática deixou de existir: se a versão nova não abrir, rodar o `install.ps1` do zip da versão anterior.
A saída que devolve o "um clique" é assinar os executáveis (custo anual, decisão do dono).

Teste do atualizador: `acervo.exe --update` com `ACERVO_UPDATE_FEED` (feed local) e `ACERVO_DOWNLOAD_DIR` (pasta
de teste) só baixa e confere; não abre exe nenhum, então não dispara o antivírus. Testar a troca de versão é rodar o
`install.ps1` de um pacote do `tools\build.ps1`.

## Como testar sem abrir jogo nenhum

Testes nunca abrem jogo de verdade (isso é com o dono). Os comandos abaixo valem para as duas janelas: na nativa, compilada, o exe é `target\release\acervo-native.exe`. Tudo roda com pasta de dados isolada (`ACERVO_HOME`) e `ACERVO_NO_TRAY=1`:

- Canal da ilha: `ACERVO_BAR_PIPE=<nome>` com `--shots` abre o canal num pipe de teste (sem a variável, teste não
  abre canal nenhum); o `--shots` tira também `1-home-ilha` (barra encaixada, simulada).
- Jogo adicionado à mão: o `--shots` adiciona um jogo inventado (`test_pick`, só em modo de teste, cria um `game.exe`
  que é uma cópia do `explorer.exe` do Windows só para ler o ícone, e quatro PNGs inventados em
  `<ACERVO_HOME>\test-manual`; o exe nunca é aberto), fotografa a janela vazia e preenchida, a página, o Início, o
  filtro, a edição (com argumentos e o ícone vindo do programa) e a remoção, e apaga o jogo no fim. Depois põe capa e
  fundo próprios num jogo da Steam da pasta de teste e tira de novo (`report.json`: `manual`, `manualEdited`,
  `manualLeft`, `storeArt`, `storeArtLeft`, `storeCoverBack`).
- Nota e tempo para zerar: o trabalhador não roda em teste, então pôr `art/<jogo>/ratings.json` inventados na pasta
  de teste antes; o `--shots` tira a ordem por nota em grade e lista, `2-game-ratings` e `1-home-ratings`
  (`report.json`: `scoreOrder`, `listCells`, `gameRatings`, `homeFacts`).
- `acervo.exe --plan <arquivo>`: escreve o comando do Jogar de cada jogo, sem abrir nada.
- Fechar ao jogar: `acervo.exe --play-test <id> --out <pasta>` abre escondido (como o `--shots`) e aperta Jogar
  naquele jogo pelo mesmo caminho do botão; ajustes são salvos e a janela fecha de verdade. Com `ACERVO_HOME` definido,
  os nomes por sessão (mutex da janela e do vigia, classe da janela do vigia) ganham um sufixo da pasta
  (`paths::instance_suffix`) e o WebView2 usa um perfil em `<ACERVO_HOME>\webview`: assim um vigia de teste
  (`acervo-tray.exe` com o mesmo `ACERVO_HOME`) roda ao lado do instalado sem encostar nele, e
  `acervo-tray.exe --simulate-foreground <pid>` fala com o de teste. Jogos à mão apontando para cópias do
  `fakegame.exe` dentro da pasta de teste; lojas apontadas para uma pasta vazia. Conferir: ligado, a janela sai com
  código 0 e grava `closed.json` logo depois do vigia ver o jogo, nenhum `msedgewebview2` daquela pasta sobra, o jogo
  continua e a sessão fica no `acervo.db` de teste; desligado, `report.json` com `result: stayed`; exe inexistente,
  `failed`; jogo que o vigia nunca vê, `timeout` (com `ACERVO_LAUNCH_WAIT` curto). Testado em 11/12/2026 (os quatro
  casos, mais um cliente de ilha falso no pipe de teste: recebeu o fim do pipe quando o Acervo saiu).
- `acervo.exe --shots <pasta>`: janela fora de todos os monitores, 3440 × 1440 físicos, fotos de Início, página do
  jogo, troca de fundo, biblioteca em cada filtro e Ajustes, na GPU integrada. Relatório em `report.json`.
- `acervo.exe --bench <segundos> --out <pasta>`: mede o fps (só com a RTX livre, `nvidia-smi`).
- `acervo.exe --update` com `ACERVO_UPDATE_FEED=<json local>` e `ACERVO_DOWNLOAD_DIR`: baixa e confere sem janela.
- `cargo run --release -p acervo_core --example scan`: leitura das lojas com tempos.
- `cargo run --release -p acervo_core --example fakegame -- <segundos>`: "jogo" falso para testar a contagem de horas.
  Com `--present <fps>` ele desenha numa janela que nunca aparece, pelo Direct3D 11 no WARP (sem placa de vídeo), e
  gera Present de verdade; com `--etl <arquivo>` grava os próprios eventos de DXGI numa sessão privada dentro do
  processo (o Windows deixa sem administrador). `acervo-tray.exe --fps-file <arquivo.etl> <pid> <saida.json>` conta
  esse arquivo pelo mesmo código da sessão ao vivo. Testado em 11/12/2026: 90 fps pedidos, 8100 quadros, média 90,0 e
  1% mais lento 89,5; outro pid, nada. O vigia de teste ao vivo (pasta isolada, jogo à mão apontando para o
  `fakegame`) sem o grupo: acesso negado anotado, horas contadas, nenhuma linha de fps. O `--shots` põe duas sessões
  inventadas na tabela `fps` da pasta de teste e tira `2-game-fps` (`gameFps` no relatório) e o estado da permissão
  (`fpsAccess`).
- Steam, o que é jogo (2.4.1): a Steam de 17/12/2026 trocou o `appcache\appinfo.vdf` pela pasta `appcache\appinfo\`
  (256 arquivos, versão 0x2a; o desenho do formato está no topo do `appinfo.rs`). Só `game`, `demo`, `mod` e `beta` entram na
  estante; se nenhum formato for entendido, tudo entra, menos a lista `NOT_GAMES`. Programa estranho na estante ou sendo
  contado: conferir primeiro se a Steam mudou esse arquivo de novo.
- Epic (2.2.3): o launcher novo (0.13x, dezembro de 2026) tirou a pasta `ProgramData\Epic\EpicGamesLauncher\Data` e passou a guardar tudo em `%LOCALAPPDATA%\com.epicgames.eglv2` (`installations.jsonl` + `cache\prod\catalog-cache.json`). O `epic.rs` lê os dois launchers e junta pelo mesmo id (`epic:<app>`, o `artifactId` do novo é o `AppName` do antigo), então horas e artes não se perdem. Motor da Unreal, plugin, asset do Fab e DLC ficam de fora. O vigia olha o topo da pasta nova (não recursivo). `ACERVO_EPIC_DIR` aponta para qualquer um dos dois: com `installations.jsonl` dentro é o novo.
- Variáveis para apontar lojas falsas: `ACERVO_STEAM_DIR`, `ACERVO_EPIC_DIR`, `ACERVO_XBOX_ROOTS`, `ACERVO_CARTUCHO_DIR`.

## Medido na janela 1.x (WebView2) (09/12/2026, 139 jogos; 11/12/2026 onde diz)

A nativa tem os números dela na seção Interface nativa.

- Biblioteca na tela: 0,75 a 1,6 s depois de abrir (a frio, com pasta isolada). Em 11/12/2026, 1.7.0 com 11 jogos
  inventados e janela escondida: 0,37 a 0,83 s, mediana 0,48 s em 8 aberturas seguidas.
- Aberto (11/12/2026, pasta de teste): ~275 MB privados no `acervo.exe` mais os 6 processos do WebView2, que somem
  em menos de 0,25 s depois que ele fecha.
- Checagem sem mudança: 2 a 5 ms; leitura completa: 139 a 308 ms.
- Vigia parado: 0 ms de CPU em 60 s, 15 MB de memória (3 MB privados); jogo novo reconhecido em ~4 s.
- Interface em 3440 × 1440 na RTX 5070: destaque do Início com 1% mais lento a 2000 fps; rolagem da biblioteca
  mediana 454 fps, 1% mais lento 208 fps.

## Versão

`2.4.1`. A versão mora no `Cargo.toml` da raiz (`[workspace.package]`, que vai para os metadados do exe pelo
`build.rs` da nativa) e no `crates/app/tauri.conf.json` (a janela antiga); os dois andam juntos com o topo do
`CHANGELOG.md`.
