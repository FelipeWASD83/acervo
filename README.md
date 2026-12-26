# Acervo

Todos os seus jogos de PC numa estante só: Steam, Epic, Xbox (Game Pass incluído) e [Cartucho](#cartucho), com horas jogadas, arte e o botão de jogar. Feito para Windows 11.

*English below.*

## O que ele faz

- **Início**: o jogo em destaque ocupa a janela, com a arte de fundo, o logo, a última vez que você jogou, o tempo total, o tamanho no disco e os botões Jogar, Favoritar e Detalhes. O app é preto e branco; o botão Jogar e alguns detalhes pegam a cor mais usada na arte do jogo. No topo, os últimos jogos em ícones redondos: clicar troca o destaque. Início, Biblioteca e Ajustes ficam em ícones no lado esquerdo.
- **Biblioteca**: grade de capas (com tamanho ajustável) ou lista com colunas, uma barra de filtros que se somam (o que mostrar, e menus de loja, gênero dos jogos da Steam e coleções), ordem (Recentes, Mais jogados, A–Z, Tamanho, Nota) e busca (tecla `/`). Coleções suas e jogos ocultos pelo clique direito na capa.
- **Página do jogo**: descrição, origem, horas, última vez, o fps que o jogo fez, tamanho, quanto leva para zerar (do HowLongToBeat), a nota do Metacritic, pasta e "Trocar fundo", que deixa escolher entre as artes disponíveis ou uma imagem sua.
- **Fps**: enquanto você joga, o processo da bandeja conta os quadros que o jogo entrega ao Windows (pelos eventos que o próprio Windows publica, como o PresentMon faz; nada entra no jogo) e guarda a média, o 1% mais lento e a última sessão. O Windows só deixa fazer isso a quem está no grupo Usuários de log de desempenho: o botão Permitir dos Ajustes põe a sua conta nele (o Windows pede confirmação) e vale depois de sair e entrar na conta. Com geração de quadros ligada, a tela mostra mais do que o número medido.
- **Fecha ao jogar**: iniciou um jogo pelo Acervo, ele fecha assim que o jogo aparece, para não ocupar memória enquanto você joga (as horas continuam na bandeja). Se o jogo não aparecer em 2 minutos, ele fica aberto e diz por quê. Dá para desligar nos Ajustes.
- **Horas**: um processo pequeno na bandeja anota quanto tempo cada jogo fica aberto. Ele começa com o Windows (dá para desligar nos Ajustes) e não fica varrendo nada: o Windows avisa quando um programa abre. Parado, gasta 0 ms de CPU por minuto e uns 15 MB de memória. A Steam já traz o histórico dela.
- **Com a [ilha](https://github.com/FelipeWASD83/ilha)**: a pílula dela, que ficava em cima da barra do topo, vira a fileira de jogos recentes (ilha 4.6.0 ou mais nova). Como funciona: `docs/canal-da-ilha.md`.
- **Uso de CPU e GPU** num canto da janela (dá para esconder).
- **Atualização**: nos Ajustes, o Acervo procura a versão nova nas releases deste repositório, baixa, confere o SHA-256 e deixa o zip na pasta Downloads. Aí é descompactar e rodar o `install.ps1` dele, que fecha o Acervo, instala a versão nova e mantém suas horas.

## Como ele acha os jogos

Ele só lê os arquivos que cada loja mantém, **nunca vasculha o disco**:

| Loja | O que é lido | Como abre |
|---|---|---|
| Steam | `libraryfolders.vdf`, `appmanifest_*.acf`, `localconfig.vdf`, o cache de arte da própria Steam | `steam://rungameid/<id>` |
| Epic | a lista de instalações do launcher novo (`installations.jsonl`) ou os manifestos `.item` do antigo | `com.epicgames.launcher://apps/...?action=launch` |
| Xbox | a lista de pacotes do Windows e o `MicrosoftGame.config` de cada jogo | `shell:AppsFolder\<app>` |
| Cartucho | a pasta `%USERPROFILE%\.cartucho`, só lendo | do mesmo jeito que o Cartucho abre |
| Outros | pastas que você escolher nos Ajustes (desligado por padrão), um nível só | o `.exe` principal, que você pode trocar |
| Adicionados por você | o `.exe` que você escolher em Biblioteca > Adicionar jogo, com nome, argumentos e artes suas | o próprio `.exe`, aberto da pasta dele, com os argumentos |
| Claude Code | os jogos adicionados à mão marcados com `"store": "claude"` no `manual.json` (os que o Claude Code criou para você) | igual aos adicionados por você |

Não usa a Web API da Steam e não pede chave dela. A lista aparece na hora (fica salva) e é conferida em segundo plano relendo só o que mudou; as pastas das lojas são vigiadas por aviso do Windows, sem varredura periódica.

### Cartucho

O Cartucho é um launcher de emuladores. Se ele estiver instalado (pasta `%USERPROFILE%\.cartucho`), os jogos dele aparecem com capa e abrem no emulador certo. Sem ele, o filtro some e nada quebra.

## Arte

Jogos da Steam usam a arte que a própria Steam já baixou. Para os outros (e para ter mais fundos para escolher), dá para colar uma chave grátis do [SteamGridDB](https://www.steamgriddb.com/profile/preferences/api) nos Ajustes. A chave fica só no seu computador. Sem chave, o Acervo usa a arte da loja ou um cartão com o nome do jogo. Em qualquer jogo, o botão Artes da página deixa pôr capa, fundo, logo e ícone seus, que vêm antes de tudo (Tirar volta para a da loja), de um arquivo ou escolhidos entre as imagens do SteamGridDB ali mesmo; se o SteamGridDB achou o jogo errado, dá para procurar o certo pelo nome. Nos Ajustes, "Usar sempre o SteamGridDB" põe a arte de lá na frente da arte da loja, por tipo. Um jogo adicionado à mão sem ícone escolhido usa o do próprio programa.

## Instalar

1. Baixe o `Acervo-<versão>-win-x64.zip` da [última release](https://github.com/FelipeWASD83/acervo/releases/latest) e descompacte.
2. Clique com o botão direito em `install.ps1` e escolha **Executar com o PowerShell** (ou rode `powershell -ExecutionPolicy Bypass -File install.ps1`).

Ele instala só para o seu usuário, sem administrador, em `%LOCALAPPDATA%\Programs\Acervo`, cria o atalho no Menu Iniciar e liga o contador de horas.

Para desinstalar: `powershell -ExecutionPolicy Bypass -File install.ps1 -Remove`. Suas horas, favoritos e arte ficam em `%USERPROFILE%\.acervo` e não são apagados.

Os executáveis não têm assinatura digital, então o Windows SmartScreen ou o antivírus podem desconfiar na primeira vez.

## Compilar

Precisa do Rust (stable, `x86_64-pc-windows-msvc`) e das Build Tools do Visual Studio com C++.

```powershell
cargo build --release -p acervo-native -p acervo-tray
powershell -ExecutionPolicy Bypass -File tools\install.ps1
```

A janela é a `acervo-native.exe` (interface nativa, Windows.UI.Composition e Direct2D, sem WebView), que vai no pacote com o nome `acervo.exe`; `tools\install.ps1` instala a partir de uma pasta com os dois exes, como a do pacote. A versão antiga em WebView2 (`crates/app`) continua no repositório porque a nativa usa os módulos dela. `tools\build.ps1` gera o pacote da release com o SHA-256. `cargo test --workspace` roda os testes (todos com dados inventados).

## Números (medidos num Core Ultra 9 285 com 139 jogos)

- Biblioteca na tela: ~0,8 s depois de abrir, a frio.
- Conferir se alguma loja mudou: 2 a 5 ms. Leitura completa: 140 a 230 ms.
- Memória com a janela aberta (133 jogos, 3440 × 1440): ~105 MB no Início e 140 a 150 MB depois de rolar a biblioteca inteira. Até a 1.7.0, com o WebView2, eram de 600 MB a mais de 1 GB.
- Rolagem e transições no ritmo do monitor (252 fps num de 250 Hz).

## Licença

MIT. A fonte Geist vem com a licença OFL dela (`ui/fonts/Geist-LICENSE.txt`).

---

## English

Acervo puts every PC game you have on one shelf: Steam, Epic, Xbox (Game Pass included) and Cartucho (an emulator launcher), with hours played, art and a Play button. It only reads the files each store keeps (it never scans your drives), shows the saved list at once and re-reads only what changed. A tiny tray process counts your hours, starts with Windows (optional) and sits at 0 ms of CPU while idle. Art comes from Steam's own cache; paste a free SteamGridDB key in Settings for the rest. Games outside every store can be added by hand (Library > Add game): pick the .exe, give it a name, launch arguments and, if you like, your own cover, background, logo and icon (any game can get its own art from the Art button, from a file or picked among SteamGridDB's pictures right there, with a search for when SteamGridDB matched the wrong game; Settings can also make SteamGridDB's art win over the store's, per kind). While you play, the tray process also counts the frames each game hands to Windows (from Windows' own Present events, the way PresentMon does, with nothing injected into the game) and the game's page shows its average frame rate, 1% low and last session; Windows only allows that for members of the Performance Log Users group, which the Allow button in Settings adds your account to (Windows asks first; sign out and back in afterwards). Each game shows how long it takes to beat (HowLongToBeat) and its Metacritic score, and the library sorts by score; both are fetched slowly in the background and cached for weeks. The window is native (no WebView), around 105 to 150 MB while open. Starting a game from Acervo closes the window once the game is up, so it holds no memory while you play (the tray keeps counting; turn it off in Settings). It never uses the Steam Web API. With [ilha](https://github.com/FelipeWASD83/ilha) 4.6.0 or later open, the island's pill stops covering the top bar and becomes its row of recent games.

Install: download `Acervo-<version>-win-x64.zip` from the latest release, unzip, run `install.ps1` with PowerShell. To update, Settings downloads and checks the new package into Downloads; unzip it and run its `install.ps1` the same way. Per-user, no admin. Your data lives in `%USERPROFILE%\.acervo`. The interface is in English and Portuguese (follows Windows, or pick in Settings). MIT license.
