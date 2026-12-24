# Use quando configurar deploy e reverse proxy

## Ambiente

- Variáveis de ambiente cuidam só de infraestrutura: porta, caminho do banco e dos modelos, pepper, chave de cifra, timeouts, limites, hosts do MCP, Litestream e logs. Lista alvo em §16 do desenho (`.env.example`).
- Comportamento funcional (Redator, embeddings, orçamentos) nunca vira variável de ambiente.
- Variáveis obrigatórias (`APP_PORT`, `TOKEN_PEPPER`, `SECRETS_KEY`) impedem o startup quando ausentes ou inválidas.
- `.env` nunca é versionado; `.env.example` só com nomes e valores de exemplo.

## Docker

- `Dockerfile` multi-stage só de produção: `chef` (`rust:1.98.0-bookworm` + `cargo-chef` fixo) → `planner` → `builder` (camada de dependências cacheada) → `runtime` (`debian:bookworm-slim`, usuário `engramind` sem privilégios, `/data` com o dono certo, link `eng`, Litestream de versão fixa, entrypoint, `HEALTHCHECK` em `/health/live`). Desde a 0.7.0, o estágio `onnxruntime` baixa o ONNX Runtime de versão e SHA-256 fixos (`ONNX_RUNTIME_VERSION`, `ONNX_RUNTIME_SHA256`) e o runtime copia só a `.so`; desde a 0.13.2 a fonte é o pacote NuGet `Microsoft.ML.OnnxRuntime` (`runtimes/linux-x64/native/libonnxruntime.so`), porque os releases do GitHub respondem 404, e o hash é o do `.nupkg`, com `ORT_DYLIB_PATH` apontando para ela; o modelo nunca entra na imagem (vai para `MODELS_PATH` no volume).
- Desenvolvimento e testes rodam fora do Docker (`cargo run -- serve`, `cargo nextest run`).
- `docker-compose.yml` com um único serviço `api`, sem perfis: `name: engramind-${APP_PORT}`, `image: ${API_IMAGE:-engramind-api:latest}`, `container_name: ${CONTAINER_NAME}`, `init: true`, `restart: unless-stopped`, limites de CPU e memória, redes externas `engramind-network` (`ENGRAMIND_NETWORK`, consumidores alcançam `http://${CONTAINER_NAME}:${APP_PORT}`) e `minio-network` (`S3_NETWORK`, Litestream) e volume nomeado `engramind-data:/data`. Antes do primeiro `up`: `docker network create engramind-network`.
- Porta padrão `8000`, registrada em `/home/used_ports`.
- `./scripts/check-compose.sh` valida o compose e o override de deploy (também no CI).
- `name` derivado de `APP_PORT` evita que stacks de devs diferentes no mesmo host disputem o mesmo projeto Compose.

## Litestream

- Binário copiado de imagem com versão fixa.
- `docker/entrypoint.sh`: `litestream restore -if-db-not-exists -if-replica-exists` e depois `exec litestream replicate -exec "engramind serve"`. Com argumentos, executa o comando informado (`docker compose exec api eng doctor`).
- `litestream.yml` (v0.5, chave `replica:` no singular) replica para o MinIO do host: bucket `ENGRAMIND_S3_BUCKET`, caminho `ENGRAMIND_S3_PATH`, endpoint `ENGRAMIND_S3_ENDPOINT`.
- `engramind doctor` lê a idade da última réplica com `litestream ltx -json -level all`; sem o binário, o item é pulado.
- `LITESTREAM_ENABLED=false` roda `engramind serve` direto; `get_status` avisa que não há backup.
- Credenciais S3 só por variável de ambiente.
- Uma instância por banco: o deploy recria o contêiner com parada curta. Nunca suba duas instâncias apontando para o mesmo volume.

## CD

- Workflow `.github/workflows/ci-cd.yml`: `Lint`, `Build tests`, `Test (i/4)`, `Compose` em todo PR e push; na `main`, `Coverage`, `Build image` (smoke test) e `Deploy production`.
- `scripts/deploy-production.ts` (copiado do `opex`) roda no servidor, sem SSH: confere o checksum, copia os arquivos Compose, faz `docker load` e `docker compose up -d --no-build --pull never api` com `docker-compose.deploy.yml` (`API_IMAGE`).
- Environment `production`: sem Secrets; Variables `DEPLOY_REMOTE_DIR`, `DEPLOY_PROJECT_NAME`, `DEPLOY_HEALTHCHECK_URL` e os opcionais `DEPLOY_SERVICE`, `DEPLOY_IMAGE_REPOSITORY`, `DEPLOY_PLATFORM`, `DEPLOY_REQUIRED_NETWORKS`.
- `Deploy production` roda no runner self-hosted do servidor (labels `self-hosted`, `deploy-srv`), um serviço do ambiente gerenciado "GitHub Runner" do Opex, com o Docker do host e `DEPLOY_REMOTE_DIR` montado no mesmo caminho. Com o runner fora do ar, o job espera na fila.
- O runner tem acesso ao Docker do servidor: só o job `deploy` o usa, só na `main`. O autor de um PR de fork pode editar o workflow, então o repositório exige aprovação para todo colaborador externo (Settings → Actions → General). Não afrouxe essa regra nem aprove PR de fork que mexa em `.github/workflows` sem revisar.
- O servidor precisa de `DEPLOY_REMOTE_DIR/.env` e das redes externas; o pipeline não os cria.
- O override adiciona `prometheus-network` e o alias `engramind-api`, sem publicar 9464. A pré-checagem inclui `prometheus-network` uma vez, mesmo com `DEPLOY_REQUIRED_NETWORKS` personalizada. Teste local: `node --test scripts/deploy-production.test.ts`. Só com `APP_ENV=production`: `PROMETHEUS_PRIVATE_ENABLED` ativa o listener privado (IP do socket, nunca headers); `UMAMI_ENDPOINT`, `UMAMI_WEBSITE_ID` e `UMAMI_HOSTNAME` juntos ativam as contagens agregadas. Ver decisão 0036.
- Rollback de imagem só sem migração nova; com migração nova, restaure do Litestream.

## Reverse proxy

- O proxy pode publicar sob qualquer prefixo e deve removê-lo ao encaminhar (`location /prefixo/ { proxy_pass http://host:porta/; }`).
- Nunca codifique o prefixo no binário.
- A raiz e `/docs` redirecionam de forma relativa para `docs/`; o Swagger carrega `../openapi.json`; o OpenAPI declara `servers: [{ url: "." }]`.
- `MCP_ALLOWED_HOSTS` inclui o hostname público entregue pelo proxy.

## Verificação focada

- `/health/live` e `/health/ready` respondem; `engramind doctor` confere integridade, migrações, extensões e idade da réplica.
- Raiz e `/docs` sem seguir redirect retornam `Location: docs/`.
- `POST <prefixo>/mcp` com Bearer e `initialize` funciona pelo prefixo público.
- Não rode a suíte completa só por uma mudança de deploy.
