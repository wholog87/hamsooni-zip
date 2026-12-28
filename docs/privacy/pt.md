# Política de privacidade do Hamsooni Zip

Esta política aplica-se ao Hamsooni Zip.

Última alteração: 2026-11-27. Esta política fica no repositório oficial do GitHub como `PRIVACY.md`. Os outros idiomas estão em `docs/privacy/`.

## Resumo numa linha

O Hamsooni Zip não recolhe informações pessoais.

Não envia informações pela Internet.

Criar e extrair arquivos acontece apenas neste PC.

## Recolha e transmissão

O Hamsooni Zip não cria contas.

Não recolhe nomes, endereços de correio, localização nem identificadores de publicidade.

Não envia registos de utilização para um servidor externo.

Não se liga para procurar atualizações.

À data de 2026-11-27, esta aplicação não tem qualquer função que envie pedidos pela Internet. Os avisos sobre pastas na nuvem olham apenas para o caminho e os atributos do ficheiro. Não usam a rede.

## Ficheiros que ficam apenas neste PC

As palavras-passe não são guardadas nas Definições.

As definições que escolher ficam apenas neste PC.

Os locais predefinidos são:

Se colocar um ficheiro `hamsooni-zip.portable` junto do exe, as definições ficam junto do exe como `hamsooni-zip.settings`.

- Definições: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Lista de agendamentos: `schedules.txt` na mesma pasta
- Registo de execução: `schedule-log.txt` na mesma pasta
- Se a palavra-passe da cópia de segurança agendada estiver ligada: `sched-pw-<número>.bin` na mesma pasta (a palavra-passe é guardada bloqueada com a proteção de dados do Windows (DPAPI), de modo que só este utilizador do Windows neste PC a pode desbloquear. É apagada quando o agendamento é eliminado ou a palavra-passe é desligada)
- Se o bloqueio de definições estiver ligado: `settings-lock.txt` na mesma pasta (apenas um hash e um sal, não a palavra-passe) e `settings-lock.fail`
- Pasta temporária: `%LOCALAPPDATA%\HamsooniZip\tmp` (limpa quando um trabalho termina ou no início seguinte)
- Registos de falha: `%LOCALAPPDATA%\HamsooniZip\crash` (não são criados no uso normal; no máximo 5 ficheiros)

Se ligar a compactação agendada, é registada uma tarefa de utilizador no Agendador de tarefas do Windows. Apagar o agendamento ou desinstalar a aplicação está pensado para remover também essa tarefa.

Se usar cópias agendadas, por padrão um arquivo de texto de registro da cópia (`_햄순이zip 백업 기록.txt`) é incluído dentro do arquivo de cópia. O registro pode conter a hora da cópia, o nome do agendamento, os nomes dos arquivos como caminhos relativos à pasta copiada e o resultado de cada um; ele não inclui seu nome de usuário nem o nome do PC. O registro é guardado apenas no seu dispositivo ou no local de salvamento que você escolheu, e o editor não o recebe nem o coleta. O registro de agendamentos deste PC (`schedule-log.txt`) guarda só quantidades e resultados, sem nomes de arquivos. Você pode desligar este recurso em cada agendamento.

Se usar a reparação de ZIP, pode aparecer uma pasta `Hamsooni Zip recovered` em Documentos apenas quando existem ficheiros reparados. Essa pasta pode permanecer depois de desinstalar a aplicação.

Os arquivos que criar ou extrair estão nos locais que escolher. A aplicação não os envia para o exterior.

O ficheiro de definições guarda valores como o tema, o idioma, o modo (Fácil, Normal, Detalhado) e as opções de ecrã. Se adicionou pastas de guarda favoritas, esses caminhos também são guardados. O registo de agendamentos pode conservar resultados e caminhos. Estes ficheiros ficam apenas neste PC.

## ZIP com índice e índice agendado (opcional)

Só quando escolhe um ZIP com índice, ou liga a inclusão do índice numa cópia de segurança agendada, o arquivo pode incluir um ficheiro de índice (`AI_INDEX.json` e semelhantes). O índice pode conter caminhos relativos dentro do arquivo, tamanhos, tipos e notas que escreveu, e conforme as definições pode incluir a data de modificação e parte de um valor de verificação. O índice é guardado apenas dentro do arquivo que criou, e o editor não o recebe nem o recolhe. Se escolher tornar o índice público, o índice e as notas podem ser lidos mesmo sem a palavra-passe. Se carregar o arquivo ou o índice para um serviço de IA ou de nuvem, esse conteúdo pode ser enviado para esse serviço; a aplicação não o carrega em seu lugar.

## Registos de falha

Um registo de falha é escrito apenas quando o programa pára de forma inesperada, ou quando escolhe guardar informação de diagnóstico.

O registo inclui valores para encontrar a causa, como a versão da aplicação, um identificador de commit, a versão do Windows, o tamanho da memória, o nome do processador, o número de núcleos e o tipo de trabalho.

Os caminhos de ficheiro são ocultados. As palavras-passe não são incluídas.

A aplicação não envia estes registos pela Internet. Ficam neste PC, a menos que copie o ficheiro.

## Análise de malware (opcional)

Apenas quando liga esta função, o conteúdo de um arquivo é mostrado à interface antivírus já instalada neste PC (Windows AMSI).

Os ficheiros não são primeiro extraídos para o disco.

O Hamsooni Zip não envia esse conteúdo pela Internet.

O que o antivírus faz segundo as suas próprias regras segue o guia desse produto.

## Crianças

Esta aplicação não é destinada apenas a crianças.

Não pergunta a idade, não cria contas infantis e não recolhe localização nem contactos.

## Contacto

Contacto: correio wholog.kr@gmail.com

Nome do editor: Wholog

## Alterações

Se esta política mudar, a data deste documento é atualizada.

Não há um desenho atual para acrescentar funções de rede. Se for feita uma alteração desse tipo, esta política será atualizada primeiro.
