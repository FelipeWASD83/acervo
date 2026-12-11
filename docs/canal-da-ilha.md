# Canal da ilha

A [ilha](https://github.com/FelipeWASD83/ilha) é uma Dynamic Island para Windows: uma pílula preta no alto do monitor
principal. Com a janela do Acervo embaixo dela, a pílula cobria o meio da barra do topo, justo a fileira de jogos
recentes. Desde a 1.3.0 a ilha vira essa parte da barra: desenha os jogos recentes na própria pílula, o Acervo esconde
a fileira dele e alinha as outras duas pílulas (o nome do app e os botões da janela) com a da ilha.

## O canal

- O Acervo abre o pipe `\\.\pipe\Acervo.Bar` enquanto a janela está aberta (`crates/app/src/island.rs`). Um cliente
  por vez; outro programa que já tenha esse nome não é seguido (`first_pipe_instance`).
- UTF-8, um objeto JSON por linha nos dois sentidos. Campo desconhecido é ignorado dos dois lados.
- A ilha confere que quem serve o pipe é o `acervo.exe` e procura o pipe a cada 5 s, ou na hora quando o Acervo vem
  para a frente. Sem a ilha, nada muda no Acervo.
- `ACERVO_BAR_PIPE=<nome>` troca o nome (os testes usam um próprio, então a ilha de verdade nunca encontra uma janela
  de teste). Rodando em modo de teste sem essa variável, o canal nem abre.

## Do Acervo para a ilha

```json
{"type":"hello","app":"acervo","version":"1.3.0"}
{"type":"bar","show":true,"games":[{"id":"steam_730","name":"...","image":"C:\\...\\bar-1a2b3c.png","color":"#d08a2c","current":true,"playing":false}]}
```

- `hello` a cada conexão.
- `bar` sempre que a fileira ou a janela muda (o mesmo conteúdo de novo não sai). `show` é verdadeiro quando a pílula
  da ilha está dentro da faixa da barra do topo (72 px de página) da janela visível e não minimizada, e há jogos.
  `games` são os mesmos da fileira (até 7, na mesma ordem): `current` é o anel do jogo em destaque no Início, `playing`
  o ponto verde de jogo aberto, `color` a cor da arte.
- `image` é uma imagem redonda de 96 px (ícone, ou capa cortada no meio) gravada em `art/<jogo>/bar-<código>.png`. O
  nome muda quando a arte muda, porque a ilha guarda cada imagem que carregou; as antigas são apagadas. Vazia enquanto
  ainda não foi feita: a ilha desenha as iniciais numa bolinha da cor do jogo.

## Da ilha para o Acervo

```json
{"cmd":"island","x":1720,"top":10,"height":45}
{"cmd":"showing","on":true}
{"cmd":"open","id":"steam_730"}
```

- `island`: onde está a pílula compacta, em pixels físicos (centro x, topo, altura). Vem ao conectar e quando muda.
- `showing`: a ilha está (ou deixou de estar) desenhando a fileira. Ela só desenha com o Acervo na frente e fora de
  jogo competitivo. Só com `showing` ligado a página esconde a fileira dela e alinha as pílulas (evento `bar` da página:
  `docked`, `center` e `height` em px da janela).
- `open`: um jogo foi clicado na ilha. O Acervo põe ele em destaque e vai para o Início (não abre o jogo).

## Testado

10/12/2026: o Acervo escondido (`--shots`) num pipe de teste e um script fazendo o papel da ilha (hello, fileira com as
7 imagens feitas, encaixe ao receber `showing`, clique chegando, fileira escondida quando a pílula sai de cima da
janela), mais a foto da barra encaixada. Do lado da ilha, o autoteste `--testar acervo` com um Acervo falso.

11/12/2026 (1.7.0, o Acervo fecha sozinho ao iniciar um jogo): com um cliente fazendo o papel da ilha num pipe de
teste, o Acervo saiu no meio da conexão e o cliente recebeu o fim do pipe na hora, sem travar. A ilha trata a queda
como antes (zera a fileira e para de desenhar; `--testar acervo`: 27 ok, com "queda avisada" e "reset limpa"), e o
`acervo.exe` deixa de ser a janela da frente, então a fileira não fica presa.
