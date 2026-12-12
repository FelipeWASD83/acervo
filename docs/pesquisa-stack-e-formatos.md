# Pesquisa: stack do app e formatos das lojas
Data: 2026-12-09 · Projeto: acervo

## Pergunta
Com que stack fazer um app de biblioteca de jogos para Windows que precisa abrir rápido, ler os arquivos que as lojas mantêm (sem vasculhar disco), contar horas por processo sem pesar e pegar arte no SteamGridDB.

## Recomendação
**Rust com Tauri 2 (2.13)** para o app de janela e um processo de bandeja separado em **Rust puro com Win32** para contar as horas. O Tauri usa o WebView2 que já vem no Windows 11, então o instalador fica pequeno e a interface é HTML/CSS (o jeito mais rápido de chegar no visual pedido: arte em tela cheia, degradê, pílulas, transições). A bandeja não carrega WebView nenhum: parada, ela gasta 0 ms de CPU por minuto e uns 15 MB de memória (medido, abaixo). O Tauri 3 ainda é alfa, então fica no 2.

## Candidatos avaliados

**Tauri 2.13 (escolhido).** Licença MIT/Apache. Janela sem moldura (`decorations: false`) com arrasto por `data-tauri-drag-region`, comandos Rust chamados da página, eventos do Rust para a página, protocolo próprio para servir as imagens do disco. Contra: a interface roda num WebView, que pesa uns 80 a 150 MB enquanto a janela está aberta. Por isso a contagem de horas não fica nele.

**egui / iced (Rust nativo).** Mais leves, mas fazer arte em tela cheia com degradê, desfoque e transições suaves dá muito mais trabalho e fica com cara de ferramenta. Descartado pelo visual.

**Electron.** Mesmo modelo de HTML, mas leva um Chromium inteiro (100+ MB no instalador) e a regra da pasta é Rust para app novo. Descartado.

**Bandeja: Win32 puro (escolhido)** contra "bandeja dentro do Tauri". Dentro do Tauri o WebView fica carregado o dia todo. Separado, o vigia é um `.exe` de poucos MB que inicia com o Windows.

## Formatos das lojas (conferidos no PC, só lendo)

- **Steam.** Pasta pela chave `HKCU\Software\Valve\Steam\SteamPath`. Bibliotecas em `steamapps/libraryfolders.vdf`; cada jogo em `appmanifest_<id>.acf` (`appid`, `name`, `installdir`, `StateFlags`, `LastPlayed`, `SizeOnDisk`). Horas e última vez em `userdata/<conta>/config/localconfig.vdf`, chave `apps/<id>` com `Playtime` (minutos) e `LastPlayed`. A conta vem do `config/loginusers.vdf` (id64 menos 76561197960265728). Para separar jogo de ferramenta (Wallpaper Engine, SteamVR, redistribuíveis) o app lê o tipo no `appcache/appinfo.vdf` binário (versão 0x29, com tabela de strings). Arte em `appcache/librarycache/<id>/`: capa `library_600x900.jpg` ou, no formato novo, `library_capsule.jpg` (às vezes numa subpasta com hash), fundo `library_hero.jpg`, logo `logo.png`, ícone `.jpg` de 40 hex na raiz. Arte personalizada do usuário em `userdata/<conta>/config/grid`. Abrir: `steam://rungameid/<id>`. **Web API da Steam: nunca.**
- **Epic, launcher novo (0.13x, dezembro de 2026).** Os dados mudaram para `%LOCALAPPDATA%\com.epicgames.eglv2` (o caminho também está em `HKCU\Software\Epic Games\EpicGamesLauncher`, valor `AppDataPath`) e a pasta antiga em `%ProgramData%` sumiu. `installations.jsonl`: primeira linha é cabeçalho, depois uma instalação por linha com `dir`, `namespace`, `itemId`, `artifactId` (o antigo `AppName`), `complete`, `launchExecutable`; plugin tem `parentInstallationId` e asset do Fab tem `isFab`. `cache\prod\catalog-cache.json`: `items.<itemId>.item` com `title`, `categories` (`games`, `engines`...), `mainGameItem` (DLC), `description` e `keyImages`. `cache\disk-size-cache.json`: tamanho por namespace e item. O link de abrir continua registrado pelo launcher novo.
- **Epic, launcher antigo.** Manifestos `.item` (JSON) em `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests`: `AppName`, `CatalogNamespace`, `CatalogItemId`, `DisplayName`, `InstallLocation`, `AppCategories` (tem `games`), `MainGameAppName` (DLC), `bIsIncompleteInstall`, `ProcessNames`, `InstallSize`. O nome às vezes vem com `®` em codificação errada; o app lê com tolerância. Descrição e arte da própria Epic saem do `Data/Catalog/catcache.bin` (base64 de um JSON com `keyImages`: `DieselGameBoxTall` capa, `DieselGameBox` fundo, `DieselGameBoxLogo`). Abrir: `com.epicgames.launcher://apps/<namespace>%3A<item>%3A<app>?action=launch&silent=true`.
- **Xbox / Game Pass.** Pastas de jogo pelo arquivo `.GamingRoot` na raiz de cada unidade (`RGBX` + contagem + caminhos UTF-16). Lista de pacotes pelo `PackageManager.FindPackagesByUserSecurityIdWithPackageTypes("", Main)` do Windows, que não pede admin; jogo é o pacote que tem `MicrosoftGame.config` (lá estão nome, executáveis, logo e o ID da loja). Abrir: `shell:AppsFolder\<AUMID>`, com o AUMID vindo do próprio pacote.
- **Cartucho.** `%USERPROFILE%\.cartucho\library.json` (`Games`: `Id`, `Name`, `Path`, `Emulator`, `Cover`) e `settings.json` (`EmulatorPaths`). Abrir igual ao cartucho: emulador com `-f -g "<jogo>"`, ou o `.exe` direto no tipo PC. Só leitura; nada no cartucho precisou mudar.

## Aviso de processo sem admin
Listar processos de tempos em tempos é o que foi pedido para evitar, e o aviso oficial de criação de processo (WMI `Win32_ProcessStartTrace` ou ETW de kernel) exige administrador. A saída usada: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`. O Windows avisa quando uma janela vem para a frente, e jogo sempre vem para a frente. Com o PID, o vigia abre o processo com `SYNCHRONIZE` e fica parado num `WaitForSingleObject` até ele fechar, sem acordar nada no meio. Uma única lista de processos é feita ao ligar, para pegar jogo que já estava aberto. A linha de comando do emulador sai do `NtQueryInformationProcess` (classe 60), que funciona sem admin para processos do mesmo usuário.

## SteamGridDB (API v2)
Base `https://www.steamgriddb.com/api/v2`, chave no cabeçalho `Authorization: Bearer <chave>`. Busca por nome em `/search/autocomplete/<nome>`; jogo da Steam direto por `/games/steam/<appid>`. Imagens em `/grids/game/<id>` (capa vertical com `dimensions=600x900,342x482,660x930`), `/heroes/game/<id>`, `/logos/game/<id>` e `/icons/game/<id>`, com `nsfw=false&humor=false`. A resposta é `{ success, data: [{ id, url, thumb, width, height, score }] }`. A chave fica num arquivo próprio na pasta de dados do app, nunca no código.

## O que eu testei
- `cargo test -p acervo_core`: 16 testes passando (leitor de VDF e appinfo, Epic, cartucho, Xbox por arquivo, escolha do `.exe` em "Outros", casamento de processo, contas de horas, plano do botão Jogar).
- Leitura de verdade das lojas num PC com 139 jogos instalados nas quatro origens: leitura completa entre 139 e 229 ms; checagem sem nada mudado: 2,3 ms. Os manifestos da Steam que são ferramentas (redistribuíveis, SteamVR, programas que não são jogo) ficaram de fora, e só eles. No Xbox, as expansões ficaram de fora e o jogo base entrou.
- Vigia, com um "jogo" falso (programa que só espera e fecha) e pasta de dados isolada: sessão de 74 s contada certa; dois processos do mesmo jogo viram uma sessão só; jogo instalado com o vigia já ligado foi reconhecido em uns 4 s; emulador falso com dois jogos, contou só o que estava na linha de comando. Parado por 60 s: **0 ms de CPU, 15 MB de memória (3 MB privados)**.

## Riscos e o que pode dar errado
- A Steam muda o formato do `librarycache` de vez em quando (mudou em 2024/2025 para `library_capsule` em subpasta). O leitor procura os dois nomes até dois níveis de pasta; se mudar de novo, a capa cai para o SteamGridDB ou o cartão com nome.
- O `appinfo.vdf` é binário e já mudou de versão (0x28 para 0x29). Se vier uma versão que o leitor não entende, nada quebra: o app só deixa de filtrar ferramentas e mostra tudo que tem manifesto.
- A URI de abrir da Epic não é documentada oficialmente; é a que o próprio launcher registra e a comunidade usa.
- Jogo que nunca vem para a frente (rodando só em segundo plano) não é contado. Não conheço jogo assim.
- Trocar de stack depois custaria a interface inteira; o núcleo (`crates/core`) é Rust puro e não depende do Tauri.

## Confirmado / inferência / incerto
Confirmado: formatos e caminhos de Steam, Epic, Xbox e cartucho (lidos neste PC); APIs do Tauri 2 (documentação oficial); campos e rotas do SteamGridDB (código do cliente oficial em Node); consumo do vigia (medido).
Inferência: que o `EVENT_SYSTEM_FOREGROUND` pega todo jogo de verdade (jogo abre janela e vem para a frente).
Incerto: a URI da Epic (fonte de comunidade, não oficial); a rota da API do SteamGridDB não foi chamada aqui porque a chave é de quem usa e é colada nos Ajustes; o teste ficou sem chave.

## Fontes
- Documentação do Tauri 2 (janela, permissões, comandos, eventos, protocolo próprio): https://v2.tauri.app
- Cliente oficial do SteamGridDB, de onde saíram rotas, parâmetros e campos: https://github.com/SteamGridDB/node-steamgriddb
- `PackageManager` do Windows: https://learn.microsoft.com/uwp/api/windows.management.deployment.packagemanager
- `SetWinEventHook`: https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook
- Formatos da Steam e da Epic: lidos nos arquivos deste PC; o projeto `tierlist-steam` da pasta já usava `localconfig.vdf` do mesmo jeito.
