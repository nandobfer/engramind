# 0036 — Coleta privada e uso agregado em produção

**Status:** aceita · **Data:** 2026-12-23

O coletor precisa ler as métricas sem guardar um token administrativo. A API preserva a autorização da decisão 0022. Um segundo listener serve somente `/metrics` na porta interna 9464, sem publicação, com verificação do IP remoto do TCP normalizado (incluindo IPv4 mapeado em IPv6) antes de ler os gauges. Cabeçalhos de proxy não participam. A rede externa precisa existir e o endereço do Prometheus deve ser fixo. O alvo é gerenciado fora do repositório.

O middleware registra uma conclusão por operação identificada no catálogo. O MCP sinaliza erros de domínio mesmo com HTTP 200. O ponto comum de consumo no `core` conta leituras e memórias entregues antes de montar webhooks, sem rótulos por canal ou destinatário.

Para acompanhar uso no Umami sem rastrear consumidores, uma tarefa Tokio separada envia um único evento por janela ativa de pelo menos 60 s. O agregado tem tamanho fixo e só recebe contagens. O site e o hostname vêm do deploy, o caminho é constante e o IP é sintético. Nenhum dado ou cabeçalho de requisição é copiado. O servidor de destino vê o par da conexão HTTPS. Não há fila persistente, redirecionamento ou retentativa: conexão limitada a 1 s, requisição a 2 s. Contenção, falha e reinício podem descartar contagens. A entrega é opcional e não participa da prontidão da API.

As duas integrações exigem produção e configuração explícita no override. O Compose base continua sem elas.
