//! Os períodos pré-carregados dos relatórios: a pessoa escolhe "Este mês" e pronto; só o
//! "Personalizado" pede datas.

use cardeal_kernel::{Data, Periodo};

/// Um período rápido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PeriodoRapido {
    Hoje,
    Ontem,
    Ultimos7,
    #[default]
    EsteMes,
    MesPassado,
    Ultimos30,
    Ultimos90,
    EsteTrimestre,
    EsteAno,
    AnoPassado,
    Personalizado,
}

impl PeriodoRapido {
    /// Na ordem em que aparecem no seletor.
    pub const TODOS: [Self; 11] = [
        Self::Hoje,
        Self::Ontem,
        Self::Ultimos7,
        Self::EsteMes,
        Self::MesPassado,
        Self::Ultimos30,
        Self::Ultimos90,
        Self::EsteTrimestre,
        Self::EsteAno,
        Self::AnoPassado,
        Self::Personalizado,
    ];

    /// O rótulo no seletor.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Hoje => "Hoje",
            Self::Ontem => "Ontem",
            Self::Ultimos7 => "Últimos 7 dias",
            Self::EsteMes => "Este mês",
            Self::MesPassado => "Mês passado",
            Self::Ultimos30 => "Últimos 30 dias",
            Self::Ultimos90 => "Últimos 90 dias",
            Self::EsteTrimestre => "Este trimestre",
            Self::EsteAno => "Este ano",
            Self::AnoPassado => "Ano passado",
            Self::Personalizado => "Escolher datas…",
        }
    }

    /// O período, dado o dia de hoje. `personalizado` é o par (de, até) já lido; sem ele, hoje.
    #[must_use]
    pub fn resolver(self, hoje: Data, personalizado: Option<(Data, Data)>) -> Periodo {
        match self {
            Self::Hoje => Periodo::novo(hoje, hoje),
            Self::Ontem => {
                let d = hoje.mais_dias(-1);
                Periodo::novo(d, d)
            }
            Self::Ultimos7 => Periodo::novo(hoje.mais_dias(-6), hoje),
            Self::EsteMes => Periodo::novo(hoje.inicio_do_mes(), hoje),
            Self::MesPassado => {
                let ant = hoje.inicio_do_mes().mais_meses(-1);
                Periodo::novo(ant.inicio_do_mes(), ant.fim_do_mes())
            }
            Self::Ultimos30 => Periodo::novo(hoje.mais_dias(-29), hoje),
            Self::Ultimos90 => Periodo::novo(hoje.mais_dias(-89), hoje),
            Self::EsteTrimestre => {
                let mes = ((hoje.mes() - 1) / 3) * 3 + 1;
                let inicio = Data::de_ymd(hoje.ano(), mes, 1).unwrap_or(hoje);
                Periodo::novo(inicio, hoje)
            }
            Self::EsteAno => Periodo::novo(hoje.inicio_do_ano(), hoje),
            Self::AnoPassado => {
                let ini = Data::de_ymd(hoje.ano() - 1, 1, 1).unwrap_or(hoje);
                let fim = Data::de_ymd(hoje.ano() - 1, 12, 31).unwrap_or(hoje);
                Periodo::novo(ini, fim)
            }
            Self::Personalizado => {
                let (de, ate) = personalizado.unwrap_or((hoje, hoje));
                Periodo::novo(de.min(ate), de.max(ate))
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(a: i32, m: u32, dia: u32) -> Data {
        Data::de_ymd(a, m, dia).unwrap()
    }

    #[test]
    fn os_periodos_rapidos_cobrem_o_calendario() {
        let hoje = d(2026, 12, 10);
        let r = |p: PeriodoRapido| p.resolver(hoje, None);
        assert_eq!(r(PeriodoRapido::Hoje), Periodo::novo(hoje, hoje));
        assert_eq!(r(PeriodoRapido::Ontem).de, d(2026, 12, 9));
        assert_eq!(r(PeriodoRapido::Ultimos7).de, d(2026, 12, 4));
        assert_eq!(
            r(PeriodoRapido::EsteMes),
            Periodo::novo(d(2026, 12, 1), hoje)
        );
        assert_eq!(
            r(PeriodoRapido::MesPassado),
            Periodo::novo(d(2026, 11, 1), d(2026, 11, 30))
        );
        assert_eq!(r(PeriodoRapido::EsteTrimestre).de, d(2026, 10, 1));
        assert_eq!(r(PeriodoRapido::EsteAno).de, d(2026, 1, 1));
        assert_eq!(
            r(PeriodoRapido::AnoPassado),
            Periodo::novo(d(2025, 1, 1), d(2025, 12, 31))
        );
        // Janeiro: o mês passado é dezembro do ano anterior.
        assert_eq!(
            PeriodoRapido::MesPassado.resolver(d(2027, 1, 5), None),
            Periodo::novo(d(2026, 12, 1), d(2026, 12, 31))
        );
        // Personalizado com as datas trocadas é ajustado.
        assert_eq!(
            PeriodoRapido::Personalizado.resolver(hoje, Some((d(2026, 3, 10), d(2026, 3, 1)))),
            Periodo::novo(d(2026, 3, 1), d(2026, 3, 10))
        );
    }
}
