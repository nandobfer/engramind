# 0037 — Gateways por assinatura no Redator

**Status:** aceita · **Data:** 2026-12-24

O OpenCode Go e o Command Code atendem vários modelos com uma chave só, mas por APIs diferentes (Chat Completions, Responses, Messages e Generate Content), e o OpenCode Go recusa chamadas sem `x-opencode-session`. Com `openai_compatible` e uma `base_url`, só parte dos modelos funcionaria, e o modelo principal e os de reserva não poderiam usar APIs diferentes.

Os dois entram como valores de `redator.provider`. O adaptador escolhe a API por modelo e reaproveita os adaptadores existentes. No OpenCode Go, a API vem do catálogo público do gateway, guardado por 1 h em memória; sem catálogo, o prefixo do nome decide. No Command Code, `claude-*` usa Messages e os demais usam Chat Completions, sem consultar o catálogo. O endereço nunca vem do catálogo.

`redator.reasoning_effort` é opcional e vale só para o modelo principal, porque os níveis aceitos mudam de modelo para modelo. Não há migração: as configurações existentes continuam iguais.
