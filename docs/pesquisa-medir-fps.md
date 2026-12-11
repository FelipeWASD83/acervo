# Pesquisa: medir o fps dos jogos pelo Acervo
Data: 2026-12-11 · Projeto: acervo

## Pergunta
Como o vigia da bandeja (Rust, sem administrador) pode saber quantos quadros por segundo cada jogo faz, sem encostar no
processo do jogo (anticheat) e sem mexer no kernel.

## Recomendação
Ler os eventos de "Present" que o próprio Windows publica pelo ETW (o mesmo caminho do PresentMon da Intel, do
FrameView da NVIDIA e do CapFrameX), direto pela API do Windows no `acervo-tray`, sem crate novo. O vigia abre a sessão
de rastreio só enquanto um jogo está aberto, conta os Present de cada processo de jogo e guarda média e 1% mais lento
por sessão de jogo. Nada é injetado no jogo e nada roda no kernel: é um consumidor de eventos em modo usuário.
O preço: o Windows só deixa abrir essa sessão para administrador **ou** para quem está no grupo "Usuários de log de
desempenho" (Performance Log Users). Uma vez só, com administrador, e depois sair e entrar na conta.

## Candidatos avaliados

**ETW pela API do Windows, no vigia (escolhido).** Provedores `Microsoft-Windows-DXGI` (evento 42, Present começou:
Direct3D 10, 11 e 12) e `Microsoft-Windows-DxgKrnl` (palavra-chave Present: eventos 184 Present, 171
PresentHistory e 215 PresentHistoryDetailed, por onde passam Vulkan, OpenGL e o resto). O id do processo vem no
cabeçalho de cada evento, então não precisa decodificar conteúdo. O `windows` 0.62 que o vigia já usa tem a API
(`StartTraceW`, `EnableTraceEx2`, `OpenTraceW`, `ProcessTrace`). Sem dependência nova, sem serviço.
Contra: precisa do grupo; conta o fps que o jogo entrega (Present), então com geração de quadros (DLSS FG,
Smooth Motion) o que aparece na tela é mais alto que o medido.

**ferrisetw 1.2.0 (MIT/Apache).** Embrulho de ETW em Rust. Funciona pelo mesmo caminho e com a mesma exigência de
grupo; não resolve nada a mais para contar eventos pelo cabeçalho e traria outra versão do crate `windows` junto.
Não escolhido.

**Serviço do PresentMon 2 (Intel, MIT).** Instala um serviço do Windows com administrador e dá uma API para apps sem
privilégio. Resolve o grupo, mas obriga a instalar o PresentMon da Intel (serviço rodando sempre) só para isso.
Não escolhido; fica como saída se o grupo for um problema.

**RivaTuner (RTSS).** Lê o fps pela memória compartilhada que o RTSS publica, mas o RTSS funciona injetando um gancho
em cada jogo, justamente o que um anticheat pode reclamar, e depende de ele estar instalado e aberto. Descartado.

**Estatística do DWM (`DwmGetCompositionTimingInfo`).** Desde o Windows 8.1 só dá a taxa da área de trabalho inteira,
e jogo em tela cheia ou flip independente nem passa pela composição. Descartado.

## O que eu testei
- `logman start acervo-probe -p Microsoft-Windows-DXGI 0x2 4 -rt -ets` no shell sem elevação: "Acesso negado".
  Confirma que sem o grupo (ou administrador) não há sessão.
- `whoami /groups`: a conta é administradora com token dividido (o administrador só vale elevado) e não está no grupo
  S-1-5-32-559.
- `wevtutil gp` nos dois provedores: GUIDs e ids conferidos no manifesto deste Windows (DXGI
  `ca11c036-0102-4a2d-a6ad-f03cfed5d3c9`, evento 42 = Present início, palavra-chave 0x2; DxgKrnl
  `802ec45a-1e99-4b83-9920-87c98277ba9d`, palavra-chave Present 0x8000000, eventos 184, 171, 215).
- Sessão privada dentro do processo (`EVENT_TRACE_PRIVATE_LOGGER_MODE | EVENT_TRACE_PRIVATE_IN_PROC`), que o Windows
  deixa abrir sem administrador: um programa de teste desenhando escondido no WARP a 90 fps gravou os próprios
  eventos de DXGI num arquivo, e o código de contagem do vigia leu 8100 quadros, média 90,0 fps e 1% mais lento
  89,5 fps (filtrando por outro pid: nada). Confirma GUID, id do evento, pid e relógio.
- O vigia ao vivo sem o grupo: acesso negado anotado uma vez, horas contadas normalmente.
- A sessão ao vivo com o grupo (e os eventos do kernel gráfico, que uma sessão privada não recebe) não foi testada
  aqui: depende de pôr a conta no grupo e sair e entrar na conta.

## Riscos e o que pode dar errado
- Um mesmo quadro gera evento em mais de um provedor (DXGI e DxgKrnl). Por isso a conta usa, a cada segundo, o
  provedor que mais contou para aquele processo, e nunca a soma.
- Jogos que apresentam por outro processo (lançador, cliente de streaming) não teriam o fps no processo do jogo.
- Com geração de quadros ligada, a medida é a do jogo, não a da tela.
- Membro do grupo pode abrir sessões de rastreio de desempenho no PC; é o mínimo de privilégio para isso, menos que
  rodar o vigia como administrador. Desfazer é tirar a conta do grupo.
- Custo de sair: é um módulo isolado no vigia; tirar não mexe em mais nada.

## Confirmado / inferência / incerto
Confirmado: precisa de administrador ou do grupo (README do PresentMon e o "Acesso negado" daqui); GUIDs, ids e
palavras-chave dos eventos (manifesto deste Windows); o PresentMon mede por esses provedores.
Inferência: Vulkan e OpenGL aparecem pelos eventos do DxgKrnl (é o que o PresentMon usa para eles); o custo de CPU de
uma sessão só com essas palavras-chave é pequeno.
Incerto: qual dos eventos do DxgKrnl cada jogo Vulkan da NVIDIA dispara; só com o grupo dá para medir.

## Fontes
- https://github.com/GameTechDev/PresentMon (README "User access denied": grupo Performance Log Users; console e
  serviço; eventos usados)
- Manifestos lidos com `wevtutil gp Microsoft-Windows-DXGI` e `wevtutil gp Microsoft-Windows-DxgKrnl` neste PC
- https://crates.io/crates/ferrisetw (versão 1.2.0)
