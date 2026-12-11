# Paridade: versão nativa x versão atual (WebView2)

Aprovada pelo dono em 11/12/2026, depois de usar (a única queixa, a rolagem pulando, foi corrigida antes): é a janela da 2.0.0.

Tudo o que a versão atual (1.7.0) faz, conferido no código (`ui/app.js`, `ui/index.html`, `ui/app.css`,
`crates/app/src/*.rs`). Cada item vira `[x]` quando a nativa (`crates/app-native`, `acervo-native.exe`) faz igual e
foi conferido. Fonte de cada grupo entre parênteses. Como cada um foi conferido e o que ficou diferente: no fim.

## Janela e barra do topo (index.html, main.rs, app.js `renderRecents`, `markNav`)

- [x] Janela sem moldura, tamanho salvo (largura, altura, maximizada), mínimo 1000 × 640, centralizada ao abrir
- [x] Abre escondida e só aparece quando a biblioteca está desenhada (o `ready`, com o tempo no log)
- [x] Uma janela só: abrir de novo traz a aberta para a frente (mutex `Local\AcervoApp`)
- [x] Faixa do topo arrasta a janela; pílula preta com a marca "Acervo"
- [x] Botões minimizar, maximizar/restaurar e fechar numa pílula preta à direita
- [x] Fileira de jogos recentes (até 7): ícone ou capa redonda, iniciais sem arte, anel no jogo em destaque (só no
      Início), ponto verde de jogo aberto, nome ao passar o mouse; clique põe em destaque e vai ao Início
- [x] Trilho de ícones à esquerda: Início, Biblioteca, separador, Ajustes; o da tela atual marcado (a página do jogo
      marca a tela de onde veio); Ajustes de novo volta para a tela anterior
- [x] Fechar a janela salva tamanho e ajustes

## Início (app.js `renderHome`, `factsHtml`, `actionsHtml`, `setStage`)

- [x] Jogo em destaque: o escolhido, senão o salvo em `featured`, senão o último jogado, senão o primeiro de A a Z (sem
      ocultos)
- [x] Arte de fundo (hero, senão capa) ocupando a janela, troca com transição suave entre duas imagens, sombra por cima;
      sem arte, fundo liso
- [x] Logo do jogo (ou o nome grande se não houver logo, ou se a logo falhar)
- [x] Fatos: jogou por último, tempo jogado, tamanho, para zerar, Metacritic (nota colorida), loja e plataforma
- [x] Botões: Jogar (ou "Jogando" com o jogo aberto) na cor da arte, Favoritar/Favorito, Detalhes
- [x] Animação de troca ao mudar o destaque
- [x] Sem jogos: texto de biblioteca vazia
- [x] Cor da arte (`--arte`) com texto preto ou branco conforme a luminância (> 0,3 preto)

## Jogar e fechar ao jogar (commands.rs `play`, autoclose.rs)

- [x] Jogar pelo mesmo `launch::plan`/`run` (exe escolhido, link da loja, pacote Xbox), guarda `featured`
- [x] Aviso "Abrindo X…" (ou "…o Acervo fecha quando o jogo aparecer"), erro "Não deu para abrir: …"
- [x] Fechar ao jogar: espera o vigia listar o jogo no `live.json` (com o mutex do vigia), salva e encerra; 2 min sem
      o jogo, fica aberto com o aviso do motivo; `ACERVO_LAUNCH_WAIT` no teste
- [x] Liga o vigia se ele não estiver rodando (`ensure_tray`)

## Página do jogo (app.js `renderGame`, `renderExe`)

- [x] Topo com o fundo do jogo, sombra, botão Voltar, logo ou nome, ações: Jogar, Favoritar, Editar (jogo à mão) ou
      Artes (os outros), Abrir pasta (desligado sem pasta), Trocar fundo, Organizar (com o número de coleções)
- [x] Sobre: descrição carregada da loja (`details`), "carregando" e "sem descrição"
- [x] Ficha: tempo jogado, última vez, tamanho, para zerar (história, extras, tudo), Metacritic, loja · plataforma,
      pasta (clicável, abre no Explorador)
- [x] Nota de onde vêm tempo e nota (HowLongToBeat, Metacritic ou os dois)
- [x] Jogos "Outros": escolha do executável (opções, o escolhido marcado, "Outro…" abre o diálogo), aviso de
      executável adivinhado
- [x] Esc volta; a página se atualiza sem recarregar a descrição quando os dados mudam

## Trocar fundo (app.js `openBackgrounds`, art.rs)

- [x] Folha com as opções (miniaturas, selo do tipo: loja, SteamGridDB, próprio…), a atual marcada
- [x] "Usar o padrão" quando há um fundo escolhido; "Escolher imagem…" (diálogo de arquivo)
- [x] Aviso de sem chave do SteamGridDB; carregando e erro

## Artes próprias e jogo adicionado à mão (app.js `openManual`, `openArt`, `drawManual`, commands.rs)

- [x] Folha de artes (qualquer jogo): quatro espaços (capa, fundo, logo, ícone) com a arte própria, ou a da loja
      apagadinha com "Trocar", ou "Escolher"; Tirar; Salvar e Cancelar
- [x] Adicionar jogo (botão da Biblioteca): escolher o programa (diálogo), nome sugerido a partir do programa (sem
      apagar o que a pessoa digitou), argumentos, as quatro artes, Adicionar
- [x] Editar jogo à mão: mesma folha, programa que sumiu avisado, Salvar, Remover (confirmação)
- [x] Erros: já existe, sem programa, sem nome, não é programa, não é imagem
- [x] Ao adicionar: aviso, abre a página do jogo novo; ao remover: aviso, volta à biblioteca
- [x] Prévias das imagens escolhidas sem mandar caminho de volta (token do `picked`)

## Biblioteca (app.js `renderLibrary`, `renderFilters`, `openDrop`, index.html)

- [x] Título com contagem ("1 jogo", "N jogos")
- [x] Botão Adicionar jogo; busca (com "/" e Ctrl+F levando até ela, filtra pelo nome)
- [x] Barra de filtros: Mostrar (Todos, Favoritos, Jogando, Últimos 30 dias, Nunca jogados, Mais de 10 h, Ocultos;
      opções vazias somem, a escolhida sempre aparece)
- [x] Menus em pílula: Loja (só com mais de uma), Gênero (só com gêneros), Coleção; escolhido em branco com x para
      limpar; contagem em cada opção; segundo clique fecha o menu
- [x] Menu de coleção: nenhuma coleção, Nova coleção…, Renomear e Apagar a escolhida
- [x] Ordem: Recentes, Mais jogados, A–Z, Tamanho, Nota (e Loja pela coluna da lista)
- [x] Tamanho das capas (120 a 300, salvo), só na grade
- [x] Grade/Lista
- [x] Grade: capa (ou cartão com o nome na cor do jogo, loja e ícone), coração de favorito, selo "Jogando", nota em
      cima da capa na ordem por Nota; nome e horas (ou loja) embaixo
- [x] Lista: cabeçalho com colunas clicáveis (Nome, Loja, Jogado, Último, Tamanho; Para zerar e Nota só texto),
      miniatura, nome com coração e "Jogando", loja · plataforma, horas, quando, tamanho, para zerar, nota
- [x] Clique abre a página do jogo (e põe em destaque); clique direito abre o menu do jogo
- [x] Vazia: "nenhum jogo" ou "nenhum com esses filtros"
- [x] Filtros, ordem, vista e tamanho salvos nos ajustes; o filtro antigo da 1.1 migra uma vez

## Menu do jogo (clique direito e Organizar) (app.js `openGameMenu`, `openMenu`)

- [x] Jogar e Favoritar (no clique direito), coleções com marca (fica aberto ao marcar), Nova coleção…, Editar ou
      Artes…, Ocultar/Mostrar
- [x] Menu dentro da janela, fecha com clique fora, rolagem, perder o foco e Esc
- [x] Coleções: criar (com o jogo dentro), renomear, apagar com confirmação; erros "já existe" e "nome vazio"; avisos
- [x] Ocultar/mostrar com aviso; oculto sai do destaque

## Ajustes (app.js `renderSettings`, commands.rs)

- [x] Idioma: Automático, Português, English (muda tudo na hora)
- [x] Contar horas desde que o Windows liga (Run do vigia)
- [x] Fechar o Acervo ao iniciar um jogo
- [x] Mostrar uso de CPU e GPU
- [x] Chave do SteamGridDB: campo de senha, Salvar, Remover, estado (salva, nenhuma, erro)
- [x] Outras pastas: ligar, lista com Remover, Adicionar pasta… (diálogo de pasta), relê as lojas
- [x] Atualização: versão, Procurar atualização, Baixar (assistido: baixa, confere o SHA-256, mostra no Explorador)
- [x] Dados: caminho da pasta e Abrir a pasta

## Coisas pequenas

- [x] Avisos (toasts) embaixo no meio, vermelhos no erro, longos quebrando em duas linhas
- [x] CPU e GPU no canto (usage.rs), parando quando a janela está escondida
- [x] Esc: fecha menu, depois folha, depois volta da página do jogo e dos Ajustes
- [x] Imagem que falha some (capa) ou vira nome (logo)
- [x] pt e en em todos os textos (`ui/i18n.js`), número no formato do idioma, "hoje", "ontem", "há N dias…"
- [x] Fonte Geist (a mesma da atual)

## Por trás (state.rs, watch.rs, art.rs, details.rs, ratings.rs, island.rs, update.rs, usage.rs, system.rs)

- [x] Lista salva na tela de cara; releitura só das lojas que mudaram, acompanhando as pastas das lojas
- [x] Horas e "jogando" do vigia (`live.json`), atualizando sozinho
- [x] Arte: Steam local, SteamGridDB com a chave, loja, próprias, ícone do exe, cor mais usada; baixando em segundo plano
- [x] Gênero da Steam, tempo para zerar e nota em segundo plano (mesmos caches)
- [x] Canal `Acervo.Bar` com a ilha (fileira, encaixe, clique), contrato em `docs/canal-da-ilha.md`
- [x] Vigia: liga se não estiver rodando; Run conforme o ajuste
- [x] Mesmos dados (`ACERVO_HOME`): ajustes, banco, coleções, ocultos, manual.json, artes

## Testes

- [x] `--shots <pasta>`: janela escondida, as mesmas fotos (nomes iguais aos da atual)
- [x] `--bench <s> --out <pasta>`: fps do Início e da rolagem da biblioteca
- [x] `--play-test <id>`
- [x] `--plan <arquivo>`

## Como foi conferido (11/12/2026)

Tudo numa cópia dos dados reais (pasta isolada em `ACERVO_HOME`, sem vigia, sem abrir jogo nenhum), janela fora de
todos os monitores em 3440 × 1440:

- **Fotos lado a lado:** `--shots` das duas versões na mesma cópia, as 36 telas com os mesmos nomes, comparadas uma a
  uma (Início, Início com a ilha, página do jogo, troca de fundo, biblioteca em cada filtro, menu de gênero, estreita,
  lista, ordem por nota, capas grandes, coleção, menu do jogo, nova coleção, Ajustes, jogo "Outros", adicionar,
  editar e remover jogo à mão, artes próprias). Relatório sem erro; os números do `report.json` (ordem por nota,
  células da lista, ficha do Início, jogo à mão, artes da loja) iguais aos da atual. Também em inglês.
- **Clique e teclado de verdade:** o `--shots` da nativa manda mensagens do Windows para a janela escondida (clique,
  clique direito, Esc, "/", digitar) e confere: trilho leva à Biblioteca, capa abre a página, Esc volta, clique direito
  abre o menu e Esc fecha, "/" vai para a busca e digitar filtra, Ajustes de novo volta, filtro Mostrar, faixa do topo
  arrasta a janela e os botões dela não (`clicks` no relatório: 10 de 10).
- **Jogar e fechar ao jogar:** `--play-test` nos quatro casos, com um vigia de teste: ligado fecha 0,35 s depois de o
  vigia ver o jogo, o jogo continua, a sessão fica no banco de teste e a ilha de teste recebe o fim do canal;
  desligado fica (`stayed`); programa sumido dá `failed`; jogo que o vigia nunca vê dá `timeout` com o aviso.
- **Atualizador:** `--update` com um feed local baixa e confere o pacote; com o SHA-256 errado recusa e não deixa nada.
- **`--plan`:** escreve o comando do Jogar de cada jogo (133 linhas na cópia), sem abrir nada.
- **No código:** janela (mínimo 1000 × 640, faixa que arrasta, botões), Esc em cadeia, Ctrl+F, erros do jogo à mão,
  "Usar o padrão" no fundo, uso de CPU e GPU (o mesmo `usage.rs`), uma janela só (o mesmo `system.rs`).

## O que ficou diferente

- Na janela Adicionar jogo, a nativa mostra o rótulo "Capa" embaixo da capa (na atual ele fica escondido atrás da
  capa preenchida).
- O selo "SteamGridDB" na miniatura da troca de fundo tem fundo escuro na nativa; na atual é texto com sombra.
- O caminho longo da pasta de dados nos Ajustes quebra a linha num ponto um pouco diferente.
- Com a pasta de dados trocada (`ACERVO_HOME`, como no script de teste), a nativa não liga o vigia nem mexe no início
  com o Windows; sem `ACERVO_HOME`, faz como a atual.
- Na foto "capas grandes", a atual deixa a bolinha do tamanho parada no valor antigo (o teste dela muda o tamanho sem
  mexer no controle); a nativa mostra no lugar certo.
