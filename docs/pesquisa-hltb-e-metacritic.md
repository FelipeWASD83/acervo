# Pesquisa: tempo para zerar (HowLongToBeat) e nota (Metacritic)
Data: 2026-12-10 · Projeto: acervo

## Pergunta
De onde o Acervo tira, sem chave e sem conta, quantas horas cada jogo leva para zerar e a nota do Metacritic, e o que
quebra com o tempo.

## Recomendação
- **Nota:** jogo da Steam primeiro pelo campo `metacritic` da página pública da loja (`appdetails`, o mesmo endereço
  que já dá a descrição e o gênero, sem chave). Sem esse campo (o publisher não ligou) e nos jogos das outras lojas,
  a busca que o próprio site do Metacritic usa (`backend.metacritic.com/finder/...`), que já devolve a nota no resultado.
- **Tempo para zerar:** a busca interna do site do HowLongToBeat (`/api/search/site`, com o token de `/init`). Não há
  outra fonte com esse dado.
- Os dois sem API oficial: pedir devagar (um jogo por vez, com pausa), guardar o resultado por jogo e só perguntar de
  novo depois de semanas; se o caminho do HLTB sumir (404), achar o novo no JavaScript do próprio site; se vier 429,
  parar e tentar no próximo início.

## Candidatos avaliados
- **Steam `appdetails?filters=metacritic`**: público, sem chave, já usado pelo Acervo. Testado: um jogo grande deu a nota com o
  endereço do Metacritic. Só cobre jogo da Steam e só quando a loja mostra a nota (sem ela, volta vazio).
  Escolhido como primeira fonte.
- **Metacritic, busca do site (`backend.metacritic.com/finder/metacritic/search/<nome>/web?mcoTypeId=13`)**: sem chave,
  JSON com título, ano, plataformas e `criticScoreSummary.score`. Testado: Hades 93, Hades II 95. Sem documentação;
  pode mudar sem aviso. Escolhido para o que a Steam não cobre.
- **Metacritic oficial**: não existe API aberta. O único caminho oficial citado é uma API paga e com aprovação
  (Fabric Origin) só de filmes e séries. Descartado.
- **Raspadores pagos (Apify, Crawlora)**: chave paga e mais um intermediário. Descartado.
- **HowLongToBeat, busca do site**: `GET /api/search/site/init?t=<ms>` devolve `{token}`; `POST /api/search/site` com
  `x-auth-token` e o corpo de busca (filtros no formato `{mode, values}` desde a reforma de out/2026). Devolve
  `comp_main`, `comp_plus`, `comp_100` em segundos. Testado com dois jogos conhecidos (tempos certos). Escolhido; é a
  única fonte.

## O que eu testei
- `appdetails?appids=<jogo com nota>&filters=metacritic` → `{"metacritic":{"score":..,"url":..}}`; um jogo sem nota → `data: []`.
- HLTB: init 200 com navegador e também com o User-Agent `Acervo/x.y` **desde que** mande `Referer` e `Origin` do site;
  sem eles, 403. Busca de dois jogos conhecidos com o corpo novo: 200 e tempos certos.
- Metacritic: busca "hades" com User-Agent `Acervo/x.y`: 200, notas certas.
- Scripts descartáveis na pasta temporária da sessão, apagados no fim.

## Riscos e o que pode dar errado
- **HLTB muda o endereço de tempos em tempos** (`/api/bleed` virou `/api/search/site` em out/2026) e passou a responder
  429 a rajadas em set/2026. O Acervo procura o caminho novo no JavaScript do site quando recebe 404, no máximo uma vez
  por rodada, e para tudo num 429. Se mudarem o formato do corpo, a busca volta vazia até alguém atualizar o código.
- **Metacritic pode mudar ou bloquear a busca interna**; aí só sobra a nota que a Steam mostra.
- **Nome diferente entre loja e site** dá "não achou" (a comparação é exata depois de limpar símbolos e palavras de
  edição, de propósito: nota errada é pior que nota nenhuma).
- **Termos de uso**: não consegui ler os termos de nenhum dos dois sites (as páginas deram 404 e 403 por aqui). Uso
  pessoal, um pedido por jogo e com cache longo é o mínimo de impacto, mas não confirmei que os termos permitem.
- Os nomes dos jogos da biblioteca vão para os dois sites (o SteamGridDB já recebe, quando tem chave).
- Sair depois é barato: o dado fica em `art/<jogo>/ratings.json`; tirar o módulo não mexe em mais nada.

## Confirmado / inferência / incerto
Confirmado: os quatro testes acima (10/12/2026); a troca de endereço do HLTB e o 429 aparecem em várias correções de
clientes abertos (fontes abaixo).
Inferência: pedir um jogo a cada ~1,5 s com cache de semanas fica longe do que dispara o 429.
Incerto: o que os termos de uso dos dois sites dizem sobre acesso automático; quanto tempo os endereços atuais duram.

## Fontes
- [GameOverview #101](https://github.com/RobertMeissner/GameOverview/pull/101), [loadout #285](https://github.com/srsholmes/loadout/pull/285): troca para `/api/search/site`.
- [hltb-client #2](https://github.com/jasielrt95/hltb-client/pull/2): token em `x-auth-token`, filtros `{mode, values}`, descoberta do caminho no JavaScript do site.
- [whatGamesNext #14](https://github.com/InvaderFry/whatGamesNext/pull/14): 429 desde set/2026 e espera antes de tentar de novo.
- [Crawlora, Metacritic em 2026](https://crawlora.net/blog/how-to-scrape-metacritic): sem API pública; a oficial paga é só de filmes e séries.
