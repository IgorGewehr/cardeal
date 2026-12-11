# Cobertura: o que a equipe pediu × o que o Lunno entrega hoje

Base: Documento de Especificação Técnica, Códigos de Operação, planilhas (plano de contas, DFC,
orçamento, cadastro de produtos, estrutura mercadológica) e as mensagens do André Camara.
Estado em 11/dez/2026.

## Feito

| Pedido | Onde está |
|---|---|
| Plano de contas padrão que já vem com o sistema | 136 contas / 75 categorias na empresa nova; as 100 contas da planilha da equipe viram teste de aceite (`aceite_equipe.rs`); "Receita de fretes" (4.25) adicionada |
| Estrutura mercadológica (4 níveis) | Estoque › Estrutura; **modelos prontos** (Supermercado com os 13 departamentos da equipe; Assistência) no assistente e em "Usar um modelo…"; nomes dos níveis por empresa (Departamento › Categoria › Subcategoria) |
| Markup divisor | `precificacao.rs`; exemplo da spec (custo 50, 25%+15%+8% → R$ 96,15) fixado em teste |
| Imposto por categoria no preço | perfil fiscal herdado do grupo/produto; ST/monofásico reduz a alíquota efetiva do Simples |
| Duplicar cadastro de produto | botão "Duplicar cadastro" no produto (copia grupo, NCM, perfil fiscal, margem, comissão; zera código de barras e estoque) |
| DFC, DRE, orçamento no padrão deles | rótulos da equipe ("Margem de contribuição financeira", "Saldo final de disponibilidades"…), 12 meses + orçado |
| Motor fiscal por Operações + Regras, semáforo, IBS/CBS | ADR-0023/0024 |
| Painel de margem, alteração em lote, importação por XML | Estoque/Preços, lote, Compras |
| IA como consultor | botão **Consultor** no cabeçalho: leitura do mês + "Pergunte ao Lunno"; só números do sistema, nunca altera dado nem decide imposto; chave por máquina |
| Relatórios por tela (PDF/Excel) | central de relatórios |

## Parcial

- **Abreviações para descrição reduzida (20 caracteres)**: a lista da equipe é palavra→abreviação, o inverso do dicionário de padronização; não semeada hoje.
- **Numeração 01–06 do plano** da equipe × códigos 4.x/5.x do sistema: equivalência por nome (de-para testado), sem renumerar.
- **Sugestão de NCM/estrutura por IA no cadastro de produto**: fora desta entrega (o Consultor cobre a leitura do negócio).
- **Painel de compras por fornecedor**: relatórios de compras existem; painel dedicado não.

## Fora do MVP (dizer claramente ao cliente)

- Open Banking, WhatsApp/OCR de documentos, Portal do Contador completo (hoje: pacote do contador e Painel do Contador básico).
- Multiusuário online (plano em `online-plano.md`).

## Aviso de privacidade do Consultor

Ao usar o Consultor, o Lunno envia à OpenAI um **resumo agregado** do mês (totais por categoria e classe, DRE, saúde, vencimentos por faixa). Não envia nomes de clientes. Sem chave, o recurso fica desligado e o resto do sistema não muda.
