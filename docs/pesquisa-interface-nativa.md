# Pesquisa: biblioteca de interface da versão nativa (sem WebView)
Data: 2026-12-11 · Projeto: acervo

## Pergunta
Com que biblioteca a versão nativa do Acervo desenha a janela, para ficar abaixo de ~150 MB no total com a
biblioteca inteira rolando e a 60 fps ou mais em 3440 × 1440, sem perder nada do visual atual.

## Recomendação
**Windows.UI.Composition pelo `windows` (windows-rs), com Direct2D e DirectWrite em WARP (Direct3D por software)**,
o mesmo caminho da ilha. Mediu 109 MB privados com 140 capas na tela, o driver incluído; a rolagem e as transições
rodam dentro do DWM, no ritmo do monitor, com o processo parado (1% de um núcleo). O Slint em software empatou na
memória (104 MB), mas gasta um núcleo inteiro enquanto qualquer coisa se mexe e fica em 138 fps; os outros
caminhos ou carregam o driver da NVIDIA (450 a 650 MB) ou não passam de 3 fps. O custo da escolha: não há widgets
prontos, então a camada de interface (layout, clique, rolagem, campo de texto, menus) é escrita no projeto.

## Candidatos avaliados

**Windows.UI.Composition + Direct2D em WARP** (windows 0.101). O compositor do sistema, o mesmo da ilha. Cada
cartão é desenhado uma vez numa superfície; rolar é mudar o deslocamento de um visual, e o DWM compõe na GPU no
processo dele, não no nosso. Prós: menor custo de CPU de todos, suavidade do monitor (250 Hz no principal), tem
desfoque, sombra, gradiente, recorte arredondado e animação por mola ou quadro-chave, a foto da janela fora da tela
funciona (Windows.Graphics.Capture, testado), licença MIT da própria Microsoft. Contras: tudo de interface é feito
à mão (campo de texto com cursor, seleção e área de transferência; menus; layout), só roda no Windows (o Acervo já é
só Windows). **Escolhido.**

**Slint 1.19.1**, renderizador por software (winit). Linguagem própria de interface, widgets prontos, campo de texto
pronto. 104 MB, mas 0,96 núcleo ocupado durante a rolagem, 138 fps de mediana e 79 no 1% mais lento: a janela
inteira é redesenhada por quadro quando a grade se move (o redesenho parcial não ajuda), e o fundo do Início em tela
cheia trocando com transição vai custar ainda mais. Licença: GPLv3, ou a "Royalty-free 2.0" que exige mostrar o
crédito do Slint (o widget `AboutSlint` numa tela de Sobre, ou o selo numa página pública de onde se baixa o
programa). O renderizador Skia na GPU funciona (603 fps), mas leva 552 MB. Não escolhido: o CPU gasto a cada
animação e a licença com crédito obrigatório, para empatar na memória.

**egui / eframe 0.38** (wgpu). Na GPU: 656 MB, 587 fps. Forçado em WARP (DX12 por software): 2,9 fps e 599 MB. O
modo imediato redesenha a janela toda todo quadro, e o wgpu carrega o driver mesmo pedindo o adaptador de software.
Fora.

**iced 0.14**. Na GPU (wgpu): 455 MB, 457 fps. No tiny-skia (software): 0,9 fps em 3440 × 1440 com as capas. Fora.

**wgpu com algo por cima** (vello, femtovg, renderizador próprio): é o mesmo caso do egui e do iced na GPU, o
driver entra no processo e a conta passa de 450 MB. Não montei protótipo separado: os três acima já usam wgpu ou
OpenGL e mostram o piso.

## O que eu testei
Protótipos descartáveis na pasta temporária da sessão, mesma tela para todos: janela 3440 × 1440 fora de todos os
monitores, fundo `#0b0c0e`, 140 capas inventadas (600 × 900, decodificadas uma vez no tamanho da tela, 176 × 264,
cantos de 8 px), nome e horas embaixo, pílula preta fixa no topo; 10 s rolando 24 px por quadro sem vsync. Um script
mede a memória privada (o que o processo tem, driver incluído) a cada 100 ms, o CPU da rolagem e as DLLs de vídeo
que entraram no processo. Rodados um por vez, com a GPU livre, em 11/12/2026:

| Protótipo | RAM privada rolando | fps mediana | fps 1% mais lento | Núcleos ocupados | Driver no processo |
|---|---|---|---|---|---|
| Composition, WARP | **109 MB** | 216 (ritmo do DWM) | 106 | **0,01** | só WARP |
| Composition, GPU | 157 MB | 215 (ritmo do DWM) | 83 | 0,02 | NVIDIA D3D11 |
| Slint, software | **104 MB** | 138 | 79 | 0,96 | nenhum |
| Slint, Skia OpenGL | 552 MB | 603 | 220 | 0,90 | NVIDIA OpenGL |
| egui, wgpu GPU | 656 MB | 587 | 238 | 0,57 | NVIDIA |
| egui, wgpu WARP | 599 MB | 2,9 | 2,4 | 12,6 | NVIDIA e WARP |
| iced, wgpu GPU | 455 MB | 457 | 148 | 0,47 | NVIDIA OpenGL |
| iced, tiny-skia | 136 MB | 0,9 | 0,6 | 1,3 | nenhum |

Para comparar, a versão atual: 74 MB no `acervo.exe` e 423 MB nos WebView2 com a janela aberta (medido em
11/12/2026), ~275 MB privados numa pasta de teste.

No Composition o "fps" é o ritmo em que o DWM compõe (o protótipo espera cada quadro do DWM com `DwmFlush`), não um
teto do programa: com o monitor de 250 Hz deu 249 numa rodada e 216 na final, e o 1% mais lento mede quadros em que a
espera perdeu um ciclo. O processo não desenha nada enquanto rola. A foto da janela fora da tela pelo
Windows.Graphics.Capture saiu certa (capas, cantos, texto e a pílula).

## Medido na versão pronta (11/12/2026)

Mesma cópia dos dados (133 jogos), `--bench 20`, janela fora da tela em 3440 × 1440, RTX 5070 livre. Memória
privada somada do processo e, na atual, de todos os processos do WebView2 dela (o driver de vídeo mora dentro do
processo, então entra na conta).

| | Início | Biblioteca rolada até o fim | Pico curto | fps Início (mediana / 1% mais lento) | fps rolagem |
|---|---|---|---|---|---|
| Atual (WebView2) | 71 + 540 a 690 MB | 71 + 1070 MB | 1161 MB | sem número útil (não redesenha) | 172 / 66 |
| Nativa, WARP (padrão) | 104 a 110 MB | 138 a 150 MB | 160 a 186 MB | 252 / 130 a 134 | 251 / 128 a 130 |
| Nativa, GPU (`ACERVO_RENDER=gpu`) | ~162 MB | 185 a 240 MB | 248 MB | 252 / 133 | 252 / 126 |

- A nativa sobe a 252 fps porque segue o monitor de 250 Hz (o Composition desenha no ritmo do DWM); o trabalho por
  quadro na rolagem é 0,03 ms de mediana e 3 ms no 1% pior. A atual mede sem vsync.
- Os picos curtos (menos de meio segundo) são a decodificação de um fundo 4K inteiro (a biblioteca `image` não lê
  o JPEG já reduzido) e a abertura da biblioteca. Para baixar o pico: o fundo grande é encolhido primeiro por média
  de blocos, direto da área recortada, e só um fundo grande é decodificado por vez. O WIC do Windows (que lê o JPEG
  reduzido) foi testado e ficou pior: pico de 214 MB e memória que não volta.
- A meta de 150 MB com a biblioteca rolando fica cumprida no estado parado (138 a 150 MB); os picos curtos passam dela.

## Riscos e o que pode dar errado
- **Trabalho:** sem widgets prontos. Campo de texto (busca, chave do SteamGridDB, nome e argumentos do jogo à mão,
  nome de coleção) com cursor, seleção, Ctrl+C/V/X/A, Home/End; acentos chegam pelo WM_CHAR, IME de idioma asiático
  fica sem suporte. Menus, folhas, rolagem com a roda e arrasto da janela também são escritos aqui.
- **Memória das superfícies:** em WARP elas ficam dentro do processo. 140 capas custaram ~30 MB; o fundo do Início em
  3440 × 1440 custa ~20 MB por imagem (dois durante a transição). Por isso as capas vão num cache de tamanho fixo (só
  as visíveis e as próximas), e a imagem é sempre decodificada no tamanho em que aparece.
- **Escala de tela:** o monitor principal dele está em 125%. O layout é em DIP e as superfícies em pixel físico.
- **Sair depois:** a lógica (lojas, horas, arte, ilha, atualizador) fica no `acervo_core` e em módulos sem
  interface; só a camada de desenho é presa ao Composition. Trocar de biblioteca seria reescrever essa camada.
- **Fonte:** Geist é woff2; o DirectWrite abre woff2 direto (`IDWriteFactory5::UnpackFontFile`), sem converter.

## Confirmado / inferência / incerto
Confirmado (medido aqui): todos os números da tabela; as DLLs de driver carregadas; a foto fora da tela no
Composition; Skia pelo wgpu no Slint não desenha com a janela fora da tela (0 quadros) e o Slint limita o redesenho
ao ritmo do monitor se não for chamado pelo winit direto; o tiny-skia ignora o canto arredondado de imagem no iced.
Inferência: com cache de capas e o fundo do Início, a nativa fica entre 110 e 145 MB; o Slint gastaria ainda mais CPU
no Início (fundo em tela cheia com transição) do que na grade.
Incerto: o custo do desfoque de fundo (`backdrop-filter` em 2 lugares do CSS atual) no DWM com a GPU ocupada por um
jogo (o Acervo fecha ao jogar, então quase não acontece); o fps de rolagem do Composition com o monitor em outra
taxa (segue a taxa do monitor).

## Fontes
- Licença do Slint (texto da Royalty-free 2.0 e o `LICENSE.md` do crate 1.19.1): https://slint.dev/terms-and-conditions
- Renderizadores e redesenho parcial do Slint: https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/
- A ilha (mesmo caminho, medido em 01/11/2026: driver da NVIDIA custando ~110 MB privados, WARP como padrão):
  `ilha/CLAUDE.md`, seção Architecture.
- Versões conferidas com `cargo search` em 11/12/2026: egui/eframe 0.38.0, iced 0.14.0, slint 1.19.1, wgpu 31.0.1,
  windows 0.101.0.
