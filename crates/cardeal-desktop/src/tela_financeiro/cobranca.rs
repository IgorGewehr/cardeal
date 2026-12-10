//! A aba "Cobrança": quem deve, quanto e há quanto tempo — o aging dos recebíveis (e, na outra
//! chave, o do que a empresa deve). Cada devedor tem o WhatsApp a um clique com a mensagem de
//! cobrança pronta.

use super::*;
use cardeal_ui::organisms::ItemBarraHorizontal;
use mod_financeiro::aging::{Aging, Devedor};
use mod_financeiro::{AgingAPagar, AgingAReceber};

impl EstadoTelaFinanceiro {
    pub(super) fn carregar_cobranca(&mut self, motor: &Motor, sessao: &Sessao) {
        let r = if self.cobranca_pagar {
            motor.consultar(sessao, "financeiro.aging_a_pagar.v1", &AgingAPagar)
        } else {
            motor.consultar(sessao, "financeiro.aging_a_receber.v1", &AgingAReceber)
        };
        self.aging = self.anotar(r);
        if !self.cobranca_pagar {
            self.carregar_fila_cobranca(motor, sessao);
        }
    }

    pub(super) fn nome_devedor(&self, d: &Devedor) -> String {
        d.contraparte.map_or_else(
            || "Sem pessoa informada".to_owned(),
            |c| {
                self.nomes
                    .get(&c.id())
                    .cloned()
                    .unwrap_or_else(|| "Pessoa".to_owned())
            },
        )
    }

    fn telefone_do_devedor(&self, d: &Devedor) -> Option<String> {
        let id = d.contraparte?.id();
        self.clientes
            .iter()
            .chain(self.fornecedores.iter())
            .find(|p| p.pessoa == id)
            .and_then(|p| p.telefone.clone())
    }
}

pub(super) fn mensagem(nome: &str, d: &Devedor) -> String {
    let primeiro = nome.split_whitespace().next().unwrap_or(nome);
    format!(
        "Olá, {primeiro}! Tudo bem? Passando para lembrar que consta em aberto conosco o valor de \
         {}, vencido há {}. Podemos combinar o pagamento? Obrigado!",
        d.vencido.formatar_com_simbolo(),
        cardeal_kernel::contagem(d.dias_do_mais_antigo, "dia", "dias")
    )
}

pub(super) fn painel_cobranca(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if let Some(p) = Abas::nova(&[(false, "Quem me deve"), (true, "A quem eu devo")])
        .selecionada(estado.cobranca_pagar)
        .id_salt("cobranca-especie")
        .mostrar(ui)
    {
        estado.cobranca_pagar = p;
        estado.carregar_cobranca(motor, sessao);
    }
    ui.add_space(Espaco::E12);

    if !estado.cobranca_pagar {
        super::regua::secao_fila(ui, motor, sessao, estado);
        ui.add_space(Espaco::E16);
    }

    let Some(aging) = estado.aging.clone() else {
        EstadoVazio::novo(Icone::Dinheiro, "Sem dados para apurar o atraso.").mostrar(ui);
        return;
    };
    let pagar = estado.cobranca_pagar;
    kpis(ui, &aging, pagar);
    ui.add_space(Espaco::E16);
    if aging.total_aberto.e_zero() {
        EstadoVazio::novo(
            Icone::Dinheiro,
            if pagar {
                "Nenhuma conta a pagar em aberto."
            } else {
                "Nada a receber em aberto."
            },
        )
        .mostrar(ui);
        return;
    }

    ui.add(Rotulo::titulo_secao("Por tempo de atraso"));
    ui.add_space(Espaco::E8);
    let barras: Vec<ItemBarraHorizontal> = aging
        .faixas
        .iter()
        .enumerate()
        .map(|(i, f)| ItemBarraHorizontal {
            rotulo: f.rotulo.clone(),
            valor: reais_para_grafico(f.valor),
            tom: Some(tom_da_faixa(i)),
        })
        .collect();
    Painel::novo().plano().mostrar(ui, |ui| {
        GraficoBarrasHorizontais::novo(&barras).mostrar(ui);
    });
    ui.add_space(Espaco::E16);
    devedores(ui, estado, &aging);
}

/// A cor da faixa de atraso (na ordem de `Aging::faixas`): o que vence ainda não pede nada
/// (neutro — em azul, a maior barra roubava o olho do atraso); o vencido há até 30 dias pede
/// atenção; dali em diante é o que a casa pode perder — a mesma
/// régua do cartão "Vencido há mais de 30 dias". (Antes, tudo verde com ▲: o dinheiro vencido
/// há 90 dias parecia boa notícia.)
const fn tom_da_faixa(indice: usize) -> Tom {
    match indice {
        0 => Tom::Neutro,
        1 => Tom::Atencao,
        _ => Tom::Negativo,
    }
}

fn kpis(ui: &mut egui::Ui, a: &Aging, pagar: bool) {
    let taxa = a
        .taxa_de_inadimplencia()
        .map_or_else(|| "—".to_owned(), |p| format!("{}%", p.formatar(1)));
    // Zero não é notícia: sem nada vencido, os cartões ficam neutros (nem verde, nem vermelho).
    let tom = if a.vencido_mais_de_30.e_positivo() {
        Tom::Negativo
    } else {
        Tom::Neutro
    };
    FaixaKpi::nova(vec![
        CartaoKpi::novo(
            if pagar {
                "Total a pagar"
            } else {
                "Total a receber"
            },
            a.total_aberto,
        )
        .tom(Tom::Neutro),
        CartaoKpi::novo("Já vencido", a.total_vencido).tom(if a.total_vencido.e_positivo() {
            Tom::Atencao
        } else {
            Tom::Neutro
        }),
        CartaoKpi::novo("Vencido há mais de 30 dias", a.vencido_mais_de_30).tom(tom),
        CartaoKpi::contagem("Inadimplência", taxa)
            .tom(tom)
            .variacao("vencido há +30 dias ÷ total em aberto"),
    ])
    .mostrar(ui);
}

/// Os devedores que a grade mostra (índices em `devedores`; `nomes` na mesma ordem): a busca
/// pelo nome (sem acento) e a ordem do cabeçalho (Nome, Vencido, A vencer, Atraso, Parcelas).
/// Sem clique, a do servidor: quem deve mais vencido primeiro.
fn devedores_visiveis(
    devedores: &[Devedor],
    nomes: &[String],
    busca: &str,
    ordenacao: Ordenacao,
) -> Vec<usize> {
    let termo = busca.trim();
    let mut indices: Vec<usize> = (0..devedores.len())
        .filter(|&i| termo.is_empty() || cardeal_kernel::texto::casa_por_palavras(&nomes[i], termo))
        .collect();
    if let Some((coluna, direcao)) = ordenacao.atual() {
        let chaves: Vec<String> = nomes
            .iter()
            .map(|n| cardeal_kernel::texto::sem_acentos(n).to_lowercase())
            .collect();
        indices.sort_by(|&i, &j| {
            let (a, b) = (&devedores[i], &devedores[j]);
            let ordem = match coluna {
                0 => chaves[i].cmp(&chaves[j]),
                1 => a.vencido.cmp(&b.vencido),
                2 => a.a_vencer.cmp(&b.a_vencer),
                3 => a.dias_do_mais_antigo.cmp(&b.dias_do_mais_antigo),
                4 => a.parcelas_vencidas.cmp(&b.parcelas_vencidas),
                _ => std::cmp::Ordering::Equal,
            };
            match direcao {
                Direcao::Ascendente => ordem,
                Direcao::Descendente => ordem.reverse(),
            }
        });
    }
    indices
}

fn devedores(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro, a: &Aging) {
    ui.add(Rotulo::titulo_secao(if estado.cobranca_pagar {
        "Quem tem contas vencidas conosco"
    } else {
        "Quem está devendo"
    }));
    ui.add_space(Espaco::E8);
    if a.devedores.is_empty() {
        EstadoVazio::novo(Icone::Dinheiro, "Nada vencido. Tudo em dia.").mostrar(ui);
        return;
    }
    BarraFiltros::nova(&mut estado.busca_devedores)
        .marcador("Buscar pelo nome")
        .mostrar(ui);
    let nomes: Vec<String> = a.devedores.iter().map(|d| estado.nome_devedor(d)).collect();
    let visiveis = devedores_visiveis(
        &a.devedores,
        &nomes,
        &estado.busca_devedores,
        estado.ordenacao_devedores,
    );
    let pagar = estado.cobranca_pagar;
    let mut colunas = vec![
        ColunaGrade::nova("Nome").largura(240.0),
        ColunaGrade::nova("Vencido").largura(130.0).numero(),
        ColunaGrade::nova("A vencer").largura(130.0).numero(),
        ColunaGrade::nova("Atraso").largura(110.0).numero(),
        ColunaGrade::nova("Parcelas").largura(90.0).numero(),
    ];
    // "Cobrar" só em quem me deve: no a pagar a coluna ficava vazia.
    if !pagar {
        colunas.push(ColunaGrade::nova("Cobrar").largura(140.0));
    }
    let grade = if pagar {
        Grade::nova(colunas)
    } else {
        Grade::nova(colunas).com_acoes()
    };
    let mut abrir: Option<String> = None;
    let resposta = grade
        .id_salt("aging-devedores")
        .ordenacao(estado.ordenacao_devedores.atual())
        .vazio("Ninguém com esse nome.")
        .mostrar(ui, visiveis.len(), |k, row| {
            let i = visiveis[k];
            let d = &a.devedores[i];
            let nome = nomes[i].clone();
            row.col(|ui| {
                ui.add(Rotulo::interface(nome.clone()));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(d.vencido).neutro());
            });
            row.col(|ui| {
                if d.a_vencer.e_zero() {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                } else {
                    ui.add(ValorDinheiro::novo(d.a_vencer).neutro());
                }
            });
            row.col(|ui| {
                let etiqueta = if d.dias_do_mais_antigo > 30 {
                    Etiqueta::negativa(format!("{} dias", d.dias_do_mais_antigo))
                } else {
                    Etiqueta::atencao(format!("{} dias", d.dias_do_mais_antigo))
                };
                ui.add(etiqueta);
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(d.parcelas_vencidas.to_string()));
            });
            if pagar {
                return;
            }
            row.col(|ui| match estado.telefone_do_devedor(d) {
                Some(tel) => {
                    if let Some(link) = crate::telefone::link_whatsapp(&tel, &mensagem(&nome, d)) {
                        if ui.add(Botao::secundario("WhatsApp").pequeno()).clicked() {
                            abrir = Some(link);
                        }
                    } else {
                        ui.add(Rotulo::apoio("telefone inválido"));
                    }
                }
                None => {
                    ui.add(Rotulo::apoio("sem telefone"));
                }
            });
        });
    let _ = estado.ordenacao_devedores.clicar(&resposta);
    if let Some(link) = abrir {
        if let Err(e) = open::that_detached(&link) {
            notificar(
                ui.ctx(),
                Notificacao::erro("Não foi possível abrir o WhatsApp").detalhe(e.to_string()),
            );
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn devedor(vencido: i64, dias: u32) -> Devedor {
        Devedor {
            contraparte: None,
            vencido: Dinheiro::reais(vencido),
            a_vencer: Dinheiro::ZERO,
            dias_do_mais_antigo: dias,
            parcelas_vencidas: 1,
        }
    }

    #[test]
    fn devedores_buscam_sem_acento_e_ordenam_pelo_cabecalho() {
        let devedores = [devedor(300, 40), devedor(100, 5), devedor(200, 90)];
        let nomes = ["Óscar Lima", "Ana Prado", "Bruno Melo"].map(String::from);
        let mut ordenacao = Ordenacao::default();
        assert_eq!(
            devedores_visiveis(&devedores, &nomes, "", ordenacao),
            [0, 1, 2],
            "sem clique, a ordem do servidor"
        );
        assert_eq!(
            devedores_visiveis(&devedores, &nomes, "oscar", ordenacao),
            [0]
        );
        let clicar = |o: &mut Ordenacao, coluna| {
            let _ = o.clicar(&cardeal_ui::organisms::RespostaGrade {
                linha_clicada: None,
                coluna_clicada: Some(coluna),
            });
        };
        clicar(&mut ordenacao, 0);
        assert_eq!(
            devedores_visiveis(&devedores, &nomes, "", ordenacao),
            [1, 2, 0]
        );
        clicar(&mut ordenacao, 3);
        clicar(&mut ordenacao, 3);
        assert_eq!(
            devedores_visiveis(&devedores, &nomes, "", ordenacao),
            [2, 0, 1],
            "o atraso maior primeiro"
        );
    }

    #[test]
    fn a_mensagem_de_cobranca_conta_os_dias_no_singular_e_no_plural() {
        assert!(mensagem("Ana Prado", &devedor(100, 1)).contains("vencido há 1 dia."));
        assert!(mensagem("Ana Prado", &devedor(100, 12)).contains("vencido há 12 dias."));
    }
}
