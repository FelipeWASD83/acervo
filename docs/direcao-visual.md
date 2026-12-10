# Direção visual do Acervo

O pedido já fixou o rumo: escuro, a arte do jogo como protagonista, pílulas (inspirado no Ellipse, sem copiar marca nem layout). As três direções abaixo variam dentro disso.

## Fechada: Sala de cinema

Sensação: abrir o app é como apagar a luz da sala; o jogo em destaque ocupa a tela e a interface some até ser chamada.
Cor: quase preto neutro (`#0b0c0e`) e quatro níveis de cinza para texto. O app é **preto e branco** (desde a 1.1.0, pedido do dono): filtros, chaves e o ícone da seção ativa são brancos. A única cor **vem da arte do jogo na tela**: o Rust pega a cor mais usada da imagem (sem sombra nem branco estourado) e ela tinge a pílula de Jogar, o coração de favorito, o anel do ícone ativo e o brilho do degradê. Menus ficam em pílulas pretas: marca, recentes e botões da janela na barra de cima, seções num trilho de ícones à esquerda. Na biblioteca, os filtros ficam numa barra só (desde a 1.2.1): o que mostrar numa pílula dividida e loja, gênero e coleções em menus que ficam brancos quando escolhidos.
Tipografia: Geist (sem serifa, variável, embutida no app). Título do jogo grande e apertado quando não há logo; o resto em 13 a 15 px, números tabulares nas horas.
Movimento: troca de destaque por dissolução da arte (240 ms) e deslize curto do texto; nada balança, nada pula.
Referência: `espetaculo-minh-pham-topo.png` (foto escura sem véu chapado, texto apoiado num degradê), `produto-linear-hero.png` (níveis de cinza sobre quase preto), pílulas do Vercel.
Decisões: degradê da esquerda para a direita de 92% a 0% sobre a arte, mais um de baixo para cima de 85%; pílula primária sólida clara com texto escuro, secundária com contorno de 1 px a 16% de branco; espaço em múltiplos de 4 e margem lateral de 64 px em tela larga.

Por que esta: é a que deixa a arte mandar de verdade e o elemento único (a cor que muda com o jogo) só faz sentido aqui.

## As outras duas (para trocar, se quiser)

**Estante de vidro fosco.** Fundo com a arte desfocada e cartões translúcidos por cima. Bonito em print, mas o desfoque em tela cheia custa GPU o tempo todo e cai no clichê de glassmorphism.

**Catálogo editorial.** Fundo grafite, capas grandes em grade com muito respiro e o destaque como uma faixa em cima. Organizado, mas a arte vira miniatura e perde o "palco".

## Sistema

- Espaço: 4, 8, 12, 16, 24, 32, 48, 64.
- Tipo: 12, 13, 15, 20, 56 (título do destaque, com `clamp`).
- Cor: fundo `#0b0c0e`, superfície `#15171b`, texto forte `#f2f3f5`, médio `#b4b8c0`, fraco `#7d828c`, borda branco 8%, destaque do app branco `#f2f3f5`, ação = cor da arte (padrão branco), pílula de menu preta a 80%, erro `#ff6b6b`, sucesso `#4ade80`.
- Raio: pílula 999 px, capa 10 px, painel 14 px.
- Tempo: 150 ms (resposta de botão) e 240 ms (troca de tela), curva de saída `cubic-bezier(0.23, 1, 0.32, 1)`; respeita "reduzir movimento" do Windows.
