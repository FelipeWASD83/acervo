# Changelog

## 2.4.1 (30/12/2026)

**Corrigido**
- Programa da Steam que não é jogo voltou a ficar fora da estante e das horas: Wallpaper Engine, SteamVR, Aseprite, DSX e parecidos. A Steam mudou em dezembro o lugar e o formato da lista que diz o que é jogo e o que é programa, e sem ela o Acervo tratava tudo como jogo. Agora ele lê a lista nova e a antiga.

## 2.4.0 (29/12/2026)

**Novo**
- O Leme (central de controle) mostra os últimos jogos com a capa, abre um deles direto e diz qual está aberto agora. O caminho é local, só do seu usuário, e jogo escondido não aparece lá.

## 2.3.0 (25/12/2026)

**Novo**
- Loja "Claude Code": os jogos que o Claude Code cria para você ficam nela, com filtro próprio na biblioteca. Eles continuam podendo ser editados e removidos como qualquer jogo adicionado à mão.
- Nesses jogos o Acervo não busca arte no SteamGridDB, nota nem tempo para zerar: eles não existem nesses sites, e o que aparecesse seria de outro jogo com o mesmo nome. As artes que você escolher pelo botão continuam funcionando.

## 2.2.3 (11/12/2026)

**Corrigido**
- Os jogos da Epic voltaram a aparecer. O launcher novo da Epic (dezembro de 2026) mudou de lugar a lista do que está instalado, e o Acervo procurava só no lugar antigo. Agora ele lê os dois launchers, e as horas e artes que você já tinha nesses jogos continuam lá. A Unreal Engine, plugins e DLC continuam fora da estante.

## 2.2.2 (11/12/2026)

**Corrigido**
- As artes que vêm sozinhas do SteamGridDB agora são as de maior resolução que o site tem. Antes vinha a mais votada, que muitas vezes era o fundo de 1920 × 620 mesmo existindo um de 3840 × 1240 (em tela larga ele ficava esticado), e logos e ícones pequenos com versões bem maiores disponíveis. Entre as do mesmo tamanho, a mais votada continua ganhando. As capas já vinham no maior tamanho que o site tem (600 × 900).
- As artes do SteamGridDB que já tinham sido baixadas pequenas são trocadas pelas maiores uma vez, aos poucos, em segundo plano. As que você escolheu não mudam.
- Em "Trocar fundo", os fundos do SteamGridDB oferecidos vêm primeiro os de 3840 × 1240.

## 2.2.1 (11/12/2026)

**Corrigido**
- O brilho colorido em volta do botão Jogar saía estourado e esquisito em monitor com HDR ligado. Com HDR, o Windows mistura as partes transparentes da janela de outro jeito e o brilho ficava umas três vezes mais forte do que devia. Agora o Acervo percebe quando a janela está numa tela com HDR (e quando você liga, desliga ou muda a janela de monitor) e acerta o brilho para ficar igual ao de uma tela comum.

**Mudou**
- O Acervo abre bem mais rápido: a primeira tela fica pronta em uns 85 ms, contra 270 a 600 ms antes. Ele lê a pasta de arte de cada jogo uma vez só (antes relia a mesma pasta várias vezes), redimensiona o fundo do destaque umas cinco vezes mais rápido e carrega os dados e o fundo ao mesmo tempo em que cria a janela.

## 2.2.0 (11/12/2026)

**Novo**
- O Acervo mede o fps dos jogos: enquanto você joga, o vigia da bandeja conta os quadros que o jogo entrega ao Windows, e a página de cada jogo mostra o fps médio, o do 1% mais lento e o da última sessão. Nada entra no jogo (o mesmo caminho do PresentMon e do FrameView), então não mexe com anticheat. Sessões de menos de 10 segundos não contam, e telas de carregamento e o jogo parado em segundo plano ficam fora da conta.
- Nos Ajustes, "Fps dos jogos" diz se a medição está ligada. O Windows só deixa medir com permissão: o botão Permitir põe a sua conta no grupo Usuários de log de desempenho (o Windows pede confirmação) e, depois de sair e entrar de novo na conta, a medição começa sozinha. Sem a permissão, as horas continuam contando como antes.

## 2.1.0 (11/12/2026)

**Novo**
- Escolher arte do SteamGridDB sem sair do Acervo: na janela Artes de qualquer jogo (e na de adicionar ou editar um jogo à mão), cada arte tem "Do SteamGridDB", que abre as imagens daquele tipo que o site tem para o jogo, 24 por vez, com "Mostrar mais" para ver o resto. A que você clicar entra como sua, no lugar da arte da loja, quando você salvar; Voltar ou Esc devolvem para a janela Artes sem perder o que já foi escolhido.
- "Não é esse jogo?": quando o SteamGridDB achou o jogo errado, dá para procurar pelo nome e escolher o certo. Num jogo da biblioteca, a troca fica guardada e as artes automáticas dele passam a vir desse jogo.
- "Usar sempre o SteamGridDB" nos Ajustes: em cada tipo de arte marcado (capa, fundo, logo, ícone), a imagem do SteamGridDB vem antes da que a loja tem, para a biblioteca inteira. As artes que você escolheu continuam na frente. Precisa da chave.

**Corrigido**
- Dois cliques rápidos nos Ajustes podiam desfazer um ao outro (o segundo voltava ao estado do primeiro). Agora os ajustes são salvos em ordem.

## 2.0.0 (11/12/2026)

**Mudou**
- A janela do Acervo agora é nativa, sem o WebView2 por baixo. Aberta, ela usa uns 105 MB no Início e 140 a 150 MB com a biblioteca inteira rolada, contra 600 MB a mais de 1 GB da versão anterior. O visual e tudo o que a 1.7.0 fazia continuam iguais: Início, biblioteca em grade e lista com os filtros, coleções, página do jogo, troca de fundo, artes próprias, jogos adicionados à mão, Ajustes, a fileira de recentes com a ilha e o fechar ao iniciar um jogo.
- Rolagem e animações seguem o ritmo do monitor (252 fps num monitor de 250 Hz), e a rolagem da roda do mouse desliza por tempo, sem trancos entre um dente e outro.
- Os dados são os mesmos (`%USERPROFILE%\.acervo`): horas, coleções, ocultos, artes e ajustes passam direto para a versão nova.

**Saiu**
- O Acervo não precisa mais do WebView2.

## 1.7.0 (11/12/2026)

**Novo**
- O Acervo fecha sozinho quando você inicia um jogo por ele, para não deixar uns 500 MB ocupados enquanto você joga. Ele espera o jogo aparecer de verdade antes de fechar e guarda antes o que estava pendente (destaque, filtros, tamanho da janela), então abre igual depois, pelo atalho ou pelo ícone da bandeja. As horas continuam sendo contadas pelo processo da bandeja, como sempre.
- Se o jogo não aparecer em 2 minutos (a loja atualizando o jogo antes, pedindo login) ou não abrir, o Acervo fica aberto e diz o que aconteceu.
- Interruptor nos Ajustes, "Fechar o Acervo ao iniciar um jogo", ligado por padrão. Desligado, a janela fica aberta como antes.

## 1.6.0 (10/12/2026)

**Novo**
- Quanto tempo leva para zerar cada jogo, do HowLongToBeat: na página do jogo aparecem as horas só da história, com extras e de tudo; no Início e na coluna Para zerar da lista, as da história.
- Nota do Metacritic em verde, amarelo ou vermelho, como no próprio site: na página do jogo, no Início e na coluna Nota da lista.
- Ordem por Nota na biblioteca (e clicando em Nota na lista): as melhores primeiro, os jogos sem nota no fim. Nessa ordem a nota aparece também em cima de cada capa.
- Os dados chegam sozinhos, devagar, um jogo por vez em segundo plano, e ficam guardados: só são buscados de novo depois de semanas. A nota vem primeiro da página pública da Steam e, para o resto, do Metacritic; o Acervo só mostra quando o nome bate certinho, porque nota de outro jogo é pior que nota nenhuma.

## 1.5.0 (10/12/2026)

**Novo**
- Artes próprias em qualquer jogo: o botão Artes na página do jogo (e no clique direito) deixa trocar a capa, o fundo, a logo e o ícone de um jogo da Steam, Epic, Xbox, Cartucho ou Outros por imagens suas. A arte que o jogo usa agora aparece apagadinha em cada espaço; Tirar volta para a da loja. Só muda no Acervo, a loja não é tocada.
- Jogo adicionado à mão aceita argumentos (como `-windowed`), que vão depois do programa ao jogar, como num atalho; aspas juntam um argumento com espaço.
- Jogo adicionado à mão sem ícone escolhido usa o ícone do próprio programa, lido do arquivo sem abrir o jogo. Trocar o programa troca o ícone junto.

## 1.4.0 (10/12/2026)

**Novo**
- Adicionar jogo à mão: na Biblioteca, o botão Adicionar jogo pede o programa (o `.exe`) e o nome, que já vem sugerido pelo nome do programa ou da pasta. Dá para pôr as suas próprias artes: capa, fundo, logo e ícone, cada uma num espaço do formato em que aparece. As imagens são copiadas para o Acervo, então as originais podem mudar de lugar. O que ficar sem arte vem do SteamGridDB (com a chave) ou vira o cartão com o nome.
- Esses jogos contam horas como os outros, têm o filtro Adicionados por você na Loja e ganham o botão Editar na página do jogo (e no clique direito): trocar nome, programa e artes, ou remover da biblioteca. Remover não mexe no programa; as horas ficam guardadas e voltam se o mesmo programa for adicionado de novo.

## 1.3.0 (10/12/2026)

**Novo**
- Com a [ilha](https://github.com/FelipeWASD83/ilha) aberta, ela não cobre mais a barra do topo: vira a fileira de jogos recentes. Os jogos aparecem redondos na pílula dela, com o anel no jogo em destaque e o ponto verde no que está aberto, e clicar num deles põe ele em destaque. O nome do app e os botões da janela ficam pretos, na altura e no meio da pílula da ilha. Quando a janela sai de baixo dela, é minimizada ou outra janela vem para a frente, tudo volta ao normal. Precisa da ilha 4.6.0 ou mais nova; sem ela, nada muda.

## 1.2.1 (10/12/2026)

**Mudou**
- O topo da biblioteca ficou mais limpo: no lugar das quatro linhas de pílulas, uma barra só. O que mostrar fica numa pílula dividida; Loja, Gênero e Coleções viram menus que mostram a escolha em branco, com um x para tirar o filtro. Ordem, tamanho das capas e grade ou lista ficam à direita, e a busca sobe para o lado do título.
- Opções de Mostrar sem nenhum jogo (como Jogando agora quando nada está aberto) somem até ter algum.
- Criar, renomear e apagar coleção agora fica também no menu Coleções.

## 1.2.0 (09/12/2026)

**Novo**
- Coleções: crie quantas quiser e ponha jogos nelas pelo clique direito na capa ou pelo botão Coleções na página do jogo. Clique direito numa coleção renomeia ou apaga (os jogos continuam na estante).
- Filtros em linhas que se somam: Mostrar (Todos, Favoritos, Jogando agora, Últimos 30 dias, Nunca jogados, Mais de 10 h, Ocultos), Loja, Gênero e Coleções. Cada pílula mostra quantos jogos ela daria com o resto do filtro; clicar de novo desliga.
- Gênero dos jogos da Steam, buscado devagar na página pública da loja (sem chave) e guardado; Epic, Xbox e Cartucho ficam sem gênero.
- Ocultar da estante: o jogo sai da biblioteca, dos recentes e do destaque, mas continua contando horas. Volta pelo filtro Ocultos.
- Vista em lista, com capa pequena, origem, tempo jogado, última vez e tamanho; clicar no título da coluna ordena.
- Controle do tamanho das capas na grade.
- Ordenar por tamanho.
- Clique direito num jogo: jogar, favoritar, coleções e ocultar.

## 1.1.0 (09/12/2026)

**Novo**
- Início, Biblioteca e Ajustes viraram ícones numa pílula preta no lado esquerdo da janela.
- A barra de cima ganhou pílulas pretas: a marca à esquerda, os jogos recentes no centro e os botões da janela à direita.

**Mudou**
- O app ficou preto e branco. A cor só aparece onde o jogo está na tela: o botão Jogar, o coração de favorito, o anel do jogo em destaque e o brilho do fundo pegam a cor mais usada na arte daquele jogo. Arte cinza deixa tudo em branco.
- Atualização pelos Ajustes: o Acervo baixa a versão nova das releases do GitHub, confere o SHA-256 e deixa o zip em Downloads para rodar o `install.ps1` dele.

**Corrigido**
- Os ícones dos jogos recentes saíam cortados em cima e embaixo.

## 1.0.0 (09/12/2026)

Primeira versão.

**Novo**
- Estante única com os jogos instalados da Steam, da Epic, do Xbox (Game Pass incluído) e do Cartucho, lidos dos arquivos que cada loja mantém, sem vasculhar o disco. Pastas próprias ("Outros") entram se você ligar nos Ajustes.
- Início com o jogo em destaque ocupando a janela: arte de fundo escurecida, logo, última vez, tempo jogado, tamanho e as pílulas Jogar, Favoritar e Detalhes. A cor da interface sai da arte do jogo.
- Barra do topo com os últimos jogos em ícones redondos e os botões da janela (sem a barra padrão do Windows).
- Página do jogo com descrição, origem, horas, última vez, tamanho, pasta e troca de fundo entre as artes disponíveis ou uma imagem sua. Nos jogos de pasta própria, dá para escolher qual executável abre.
- Biblioteca em grade de capas com filtros (Todos, Favoritos, Steam, Epic, Xbox, Cartucho, Outros), ordem (Recentes, Mais jogados, A–Z) e busca.
- Contagem de horas por um processo leve na bandeja, que inicia com o Windows (dá para desligar). A Steam traz o histórico dela; o resto é contado pelo Acervo. Cópia diária do banco de horas.
- Arte da Steam vinda do próprio cache da Steam; SteamGridDB para o resto, com a sua chave (opcional).
- Uso de CPU e GPU num canto da janela.
- Atualização pelo próprio app, a partir das releases do GitHub, com conferência do SHA-256.
- Interface em português e inglês.
