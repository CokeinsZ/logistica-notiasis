//! Quién trabaja cada pedido pendiente (fase 8).
//!
//! - **Cartera** (pedido del usuario, 09/12/2026): los países o las cuentas cuyos pedidos atiende cada persona, para
//!   tener confirmadoras aparte por cuenta o por país. Una cuenta la atienden quienes la tienen en su cartera
//!   (directamente o por su país); si nadie la tiene, la atiende quien no tiene cartera. Sin ninguna cartera en la
//!   empresa, todos atienden todo, como antes.
//! - **Asignación** de un pedido: la toma («lo estoy gestionando», GES-15), que vence sola; el reparto de un
//!   administrador entre quienes confirman (GES-16) y la asignación a mano.
//!
//! En su Mi día, cada persona ve los pedidos de su cartera que no son de otra persona, más los que le asignaron; los
//! que otra está gestionando (tomados) van al final de su color, con quién los tiene. El equipo ve todo.

use std::collections::{BTreeSet, HashMap};

use jiff::{SignedDuration, Timestamp};
use nucleo::IdUsuario;

/// Lo que dura una toma: si en ese tiempo no se registra nada, el pedido queda libre otra vez.
pub(crate) const DURACION_DE_LA_TOMA: SignedDuration = SignedDuration::from_mins(15);

/// Una cuenta de pedidos de la empresa (una fuente de `pedidos`: una por cuenta de Dropi), con su país.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cuenta {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    /// ISO 3166-1 alfa-2 (`CO`).
    pub(crate) pais: String,
}

/// Lo que atiende una persona: países enteros (también las cuentas que se conecten después) y cuentas sueltas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cartera {
    pub(crate) paises: BTreeSet<String>,
    pub(crate) cuentas: BTreeSet<i64>,
}

impl Cartera {
    pub(crate) fn vacia(&self) -> bool {
        self.paises.is_empty() && self.cuentas.is_empty()
    }

    fn cubre(&self, cuenta: &Cuenta) -> bool {
        self.cuentas.contains(&cuenta.id) || self.paises.contains(&cuenta.pais)
    }
}

/// Las carteras de las personas de una empresa (solo las que tienen algo).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Carteras(HashMap<IdUsuario, Cartera>);

impl Carteras {
    pub(crate) fn nuevas(carteras: impl IntoIterator<Item = (IdUsuario, Cartera)>) -> Self {
        Self(carteras.into_iter().filter(|(_, c)| !c.vacia()).collect())
    }

    /// Si alguien tiene cartera. Sin ninguna, todos atienden todo.
    pub(crate) fn hay(&self) -> bool {
        !self.0.is_empty()
    }

    pub(crate) fn de(&self, persona: IdUsuario) -> Option<&Cartera> {
        self.0.get(&persona)
    }

    /// Quienes tienen la cuenta en su cartera (directamente o por su país).
    pub(crate) fn la_tienen(&self, cuenta: &Cuenta) -> Vec<IdUsuario> {
        let mut personas: Vec<IdUsuario> = self
            .0
            .iter()
            .filter(|(_, c)| c.cubre(cuenta))
            .map(|(p, _)| *p)
            .collect();
        personas.sort_unstable();
        personas
    }

    /// Si `persona` atiende los pedidos de `cuenta`: la tiene en su cartera o, si no tiene cartera, nadie la tiene.
    /// Una cuenta que no se conoce (`None`) es como una que nadie tiene.
    pub(crate) fn atiende(&self, persona: IdUsuario, cuenta: Option<&Cuenta>) -> bool {
        match (self.de(persona), cuenta) {
            (Some(cartera), Some(cuenta)) => cartera.cubre(cuenta),
            (Some(_), None) => false,
            (None, Some(cuenta)) => !self.0.values().any(|c| c.cubre(cuenta)),
            (None, None) => true,
        }
    }

    /// Las cuentas que atiende una persona, en el orden dado.
    pub(crate) fn cuentas_de<'a>(&self, persona: IdUsuario, cuentas: &'a [Cuenta]) -> Vec<&'a Cuenta> {
        cuentas
            .iter()
            .filter(|c| self.atiende(persona, Some(c)))
            .collect()
    }

    /// Solo las de `personas` (quienes confirman hoy): la cartera de alguien que ya no confirma (bloqueada, sin
    /// permiso o administradora) no le quita las cuentas a las demás.
    pub(crate) fn solo_de(&self, personas: &[IdUsuario]) -> Self {
        Self(
            self.0
                .iter()
                .filter(|(p, _)| personas.contains(p))
                .map(|(p, c)| (*p, c.clone()))
                .collect(),
        )
    }

    /// FNV-1a de 64 bits sobre «persona:países|cuentas» de cada una, en orden: cambia con cualquier cambio.
    pub(crate) fn version(&self) -> String {
        let mut personas: Vec<&IdUsuario> = self.0.keys().collect();
        personas.sort_unstable();
        let canonico = personas
            .into_iter()
            .map(|p| {
                let c = &self.0[p];
                let paises: Vec<&str> = c.paises.iter().map(String::as_str).collect();
                let cuentas: Vec<String> = c.cuentas.iter().map(i64::to_string).collect();
                format!("{}:{}|{}", p.valor(), paises.join(","), cuentas.join(","))
            })
            .collect::<Vec<_>>()
            .join("\n");
        let huella = canonico.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        format!("{huella:016x}")
    }
}

/// De dónde viene la asignación de un pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origen {
    /// GES-15 · «Lo estoy gestionando»: vence sola.
    Toma,
    /// GES-16 · El reparto de un administrador.
    Reparto,
    /// Un administrador se lo dio a alguien.
    Manual,
}

impl Origen {
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Toma => "toma",
            Self::Reparto => "reparto",
            Self::Manual => "manual",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        match clave {
            "toma" => Some(Self::Toma),
            "reparto" => Some(Self::Reparto),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// A quién le toca un pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asignacion {
    pub(crate) pedido: i64,
    pub(crate) usuario: IdUsuario,
    pub(crate) origen: Origen,
    pub(crate) asignada_en: Timestamp,
    /// Solo la toma.
    pub(crate) vence_en: Option<Timestamp>,
}

impl Asignacion {
    /// Una toma vencida ya no cuenta: el pedido está libre.
    pub(crate) fn vigente(&self, ahora: Timestamp) -> bool {
        self.vence_en.is_none_or(|vence| vence > ahora)
    }
}

/// Qué es un pedido pendiente para una persona, en su Mi día.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParaLaPersona {
    /// Se lo asignaron (reparto o a mano) o lo tomó ella.
    Suyo,
    /// De su cartera y sin nadie.
    Libre,
    /// De su cartera, pero otra persona lo está gestionando: sale al final de su color, con quién lo tiene.
    TomadoPorOtra(IdUsuario),
    /// Repartido o asignado a otra persona, o de una cuenta que no atiende: no sale.
    NoEsSuyo,
}

pub(crate) fn para_la_persona(
    persona: IdUsuario,
    cuenta: Option<&Cuenta>,
    asignacion: Option<&Asignacion>,
    carteras: &Carteras,
    ahora: Timestamp,
) -> ParaLaPersona {
    match asignacion.filter(|a| a.vigente(ahora)) {
        Some(a) if a.usuario == persona => ParaLaPersona::Suyo,
        Some(a) if a.origen != Origen::Toma => ParaLaPersona::NoEsSuyo,
        _ if !carteras.atiende(persona, cuenta) => ParaLaPersona::NoEsSuyo,
        Some(a) => ParaLaPersona::TomadoPorOtra(a.usuario),
        None => ParaLaPersona::Libre,
    }
}

/// GES-15 · Lo que pasa cuando una persona toma un pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toma {
    /// Queda tomado por ella (o se renueva su toma).
    Tomar,
    /// Ya se lo asignaron: no hace falta tomarlo.
    YaEsSuyo,
}

/// Una persona puede tomar un pedido libre, con una toma vencida o tomado por ella. Si es de otra, dice de quién.
pub(crate) fn tomar(
    persona: IdUsuario,
    actual: Option<&Asignacion>,
    ahora: Timestamp,
) -> Result<Toma, IdUsuario> {
    match actual.filter(|a| a.vigente(ahora)) {
        None => Ok(Toma::Tomar),
        Some(a) if a.usuario != persona => Err(a.usuario),
        Some(a) if a.origen == Origen::Toma => Ok(Toma::Tomar),
        Some(_) => Ok(Toma::YaEsSuyo),
    }
}

/// Un pedido libre por repartir: su cuenta y quién lo gestionó por última vez.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PorRepartir<'a> {
    pub(crate) pedido: i64,
    pub(crate) cuenta: Option<&'a Cuenta>,
    pub(crate) ultima: Option<IdUsuario>,
}

/// Cómo quedó un reparto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reparto {
    /// (pedido, persona), en el orden de la ruta.
    pub(crate) asignaciones: Vec<(i64, IdUsuario)>,
    /// Los que no atiende ninguna de las personas.
    pub(crate) sin_quien: usize,
}

/// GES-16 · Reparte los pedidos (en el orden de la ruta) entre `personas` (quienes confirman, en el orden en que se
/// muestran). Cada uno vuelve a quien lo gestionó por última vez, si lo atiende: el cliente sigue con la misma
/// persona. Los demás van a quien menos tiene entre quienes los atienden, contando lo que ya tenían asignado
/// (`ya_tienen`). Los que no atiende nadie quedan sin repartir.
pub(crate) fn repartir(
    pedidos: &[PorRepartir<'_>],
    personas: &[IdUsuario],
    carteras: &Carteras,
    ya_tienen: &HashMap<IdUsuario, usize>,
) -> Reparto {
    let mut cuantos: HashMap<IdUsuario, usize> = personas
        .iter()
        .map(|p| (*p, ya_tienen.get(p).copied().unwrap_or(0)))
        .collect();
    let mut para: HashMap<i64, IdUsuario> = HashMap::new();
    for p in pedidos {
        if let Some(ultima) = p.ultima
            && personas.contains(&ultima)
            && carteras.atiende(ultima, p.cuenta)
        {
            para.insert(p.pedido, ultima);
            *cuantos.entry(ultima).or_default() += 1;
        }
    }
    let mut sin_quien = 0;
    let restantes: Vec<&PorRepartir<'_>> = pedidos.iter().filter(|p| !para.contains_key(&p.pedido)).collect();
    for p in restantes {
        let elegida = personas
            .iter()
            .enumerate()
            .filter(|(_, persona)| carteras.atiende(**persona, p.cuenta))
            .min_by_key(|(orden, persona)| (cuantos.get(persona).copied().unwrap_or(0), *orden))
            .map(|(_, persona)| *persona);
        match elegida {
            Some(persona) => {
                para.insert(p.pedido, persona);
                *cuantos.entry(persona).or_default() += 1;
            }
            None => sin_quien += 1,
        }
    }
    Reparto {
        asignaciones: pedidos
            .iter()
            .filter_map(|p| para.get(&p.pedido).map(|persona| (p.pedido, *persona)))
            .collect(),
        sin_quien,
    }
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const ANA: IdUsuario = IdUsuario::nuevo(1);
    const BETO: IdUsuario = IdUsuario::nuevo(2);
    const CARLA: IdUsuario = IdUsuario::nuevo(3);

    fn cuenta(id: i64, pais: &str) -> Cuenta {
        Cuenta {
            id,
            nombre: format!("Cuenta {id}"),
            pais: pais.into(),
        }
    }

    fn cartera(paises: &[&str], cuentas: &[i64]) -> Cartera {
        Cartera {
            paises: paises.iter().map(|p| (*p).to_owned()).collect(),
            cuentas: cuentas.iter().copied().collect(),
        }
    }

    fn ahora() -> Timestamp {
        "2026-12-10T15:00:00Z".parse().unwrap()
    }

    fn asignacion(usuario: IdUsuario, origen: Origen, vence_en_minutos: Option<i64>) -> Asignacion {
        Asignacion {
            pedido: 1,
            usuario,
            origen,
            asignada_en: ahora() - SignedDuration::from_mins(5),
            vence_en: vence_en_minutos.map(|m| ahora() + SignedDuration::from_mins(m)),
        }
    }

    #[test]
    fn sin_carteras_todos_atienden_todo() {
        let carteras = Carteras::nuevas([(ANA, Cartera::default())]);
        assert!(!carteras.hay(), "una cartera vacía no cuenta");
        let co = cuenta(1, "CO");
        assert!(carteras.atiende(ANA, Some(&co)) && carteras.atiende(BETO, Some(&co)));
        assert!(carteras.atiende(BETO, None));
    }

    #[test]
    fn un_pais_asignado_es_de_quienes_lo_tienen_y_el_resto_de_quienes_no_tienen_cartera() {
        // Carla atiende Guatemala; Ana y Beto no tienen cartera.
        let carteras = Carteras::nuevas([(CARLA, cartera(&["GT"], &[]))]);
        let co = cuenta(1, "CO");
        let gt = cuenta(2, "GT");
        let gt_nueva = cuenta(3, "GT");
        assert!(carteras.atiende(CARLA, Some(&gt)) && carteras.atiende(CARLA, Some(&gt_nueva)));
        assert!(!carteras.atiende(CARLA, Some(&co)), "Carla solo atiende lo suyo");
        assert!(carteras.atiende(ANA, Some(&co)) && carteras.atiende(BETO, Some(&co)));
        assert!(!carteras.atiende(ANA, Some(&gt)), "Guatemala ya es de Carla");
        assert_eq!(carteras.la_tienen(&gt), [CARLA]);
        assert!(carteras.la_tienen(&co).is_empty());
        let cuentas = [co.clone(), gt.clone(), gt_nueva];
        assert_eq!(carteras.cuentas_de(ANA, &cuentas), [&co]);
        assert_eq!(carteras.cuentas_de(CARLA, &cuentas).len(), 2);
        assert!(!carteras.atiende(CARLA, None) && carteras.atiende(ANA, None));
    }

    #[test]
    fn una_cuenta_suelta_y_un_pais_se_suman() {
        // Beto atiende la cuenta 2 (Colombia); Ana, todo Colombia: la 2 es de los dos y la 1 solo de Ana.
        let carteras = Carteras::nuevas([(BETO, cartera(&[], &[2])), (ANA, cartera(&["CO"], &[]))]);
        let una = cuenta(1, "CO");
        let dos = cuenta(2, "CO");
        assert_eq!(carteras.la_tienen(&dos), [ANA, BETO]);
        assert_eq!(carteras.la_tienen(&una), [ANA]);
        assert!(!carteras.atiende(BETO, Some(&una)));
        assert!(
            !carteras.atiende(CARLA, Some(&una)),
            "sin cartera, solo lo que nadie tiene"
        );
    }

    #[test]
    fn la_version_cambia_con_la_cartera_y_solo_cuentan_quienes_confirman() {
        let antes = Carteras::nuevas([(CARLA, cartera(&["GT"], &[]))]);
        let despues = Carteras::nuevas([(CARLA, cartera(&["GT"], &[4]))]);
        assert_ne!(antes.version(), despues.version());
        assert_eq!(
            antes.version(),
            Carteras::nuevas([(CARLA, cartera(&["GT"], &[]))]).version()
        );
        assert_ne!(antes.version(), Carteras::default().version());
        // Si Carla ya no confirma, Guatemala vuelve a ser de quienes no tienen cartera.
        let sin_carla = antes.solo_de(&[ANA, BETO]);
        assert!(!sin_carla.hay());
        assert!(sin_carla.atiende(ANA, Some(&cuenta(2, "GT"))));
    }

    #[test]
    fn en_mi_dia_cada_quien_ve_lo_suyo_lo_libre_y_lo_tomado_por_otra() {
        let carteras = Carteras::nuevas([(CARLA, cartera(&["GT"], &[]))]);
        let co = cuenta(1, "CO");
        let gt = cuenta(2, "GT");
        let ver = |persona, cuenta, a: Option<&Asignacion>| {
            para_la_persona(persona, Some(cuenta), a, &carteras, ahora())
        };
        assert_eq!(ver(ANA, &co, None), ParaLaPersona::Libre);
        assert_eq!(ver(ANA, &gt, None), ParaLaPersona::NoEsSuyo);
        let tomado_por_beto = asignacion(BETO, Origen::Toma, Some(10));
        assert_eq!(
            ver(ANA, &co, Some(&tomado_por_beto)),
            ParaLaPersona::TomadoPorOtra(BETO)
        );
        assert_eq!(ver(BETO, &co, Some(&tomado_por_beto)), ParaLaPersona::Suyo);
        let vencido = asignacion(BETO, Origen::Toma, Some(-1));
        assert_eq!(
            ver(ANA, &co, Some(&vencido)),
            ParaLaPersona::Libre,
            "la toma vencida no cuenta"
        );
        let repartido_a_beto = asignacion(BETO, Origen::Reparto, None);
        assert_eq!(ver(ANA, &co, Some(&repartido_a_beto)), ParaLaPersona::NoEsSuyo);
        // Uno de Colombia que le dieron a mano a Carla: lo ve aunque no sea de su cartera.
        let a_mano = asignacion(CARLA, Origen::Manual, None);
        assert_eq!(ver(CARLA, &co, Some(&a_mano)), ParaLaPersona::Suyo);
        // Uno de Guatemala tomado por Carla: Ana no lo ve (no es de su cartera).
        let tomado_por_carla = asignacion(CARLA, Origen::Toma, Some(10));
        assert_eq!(ver(ANA, &gt, Some(&tomado_por_carla)), ParaLaPersona::NoEsSuyo);
    }

    #[test]
    fn se_toma_lo_libre_lo_vencido_o_lo_propio() {
        assert_eq!(tomar(ANA, None, ahora()), Ok(Toma::Tomar));
        let de_beto = asignacion(BETO, Origen::Toma, Some(10));
        assert_eq!(tomar(ANA, Some(&de_beto), ahora()), Err(BETO));
        assert_eq!(
            tomar(BETO, Some(&de_beto), ahora()),
            Ok(Toma::Tomar),
            "renueva la suya"
        );
        let vencida = asignacion(BETO, Origen::Toma, Some(-1));
        assert_eq!(tomar(ANA, Some(&vencida), ahora()), Ok(Toma::Tomar));
        let repartido = asignacion(ANA, Origen::Reparto, None);
        assert_eq!(tomar(ANA, Some(&repartido), ahora()), Ok(Toma::YaEsSuyo));
        assert_eq!(tomar(BETO, Some(&repartido), ahora()), Err(ANA));
    }

    #[test]
    fn el_reparto_devuelve_cada_cliente_a_quien_lo_gestiono_y_equilibra_lo_demas() {
        let co = cuenta(1, "CO");
        let gt = cuenta(2, "GT");
        let carteras = Carteras::nuevas([(CARLA, cartera(&["GT"], &[]))]);
        let pedido = |id, cuenta, ultima| PorRepartir {
            pedido: id,
            cuenta: Some(cuenta),
            ultima,
        };
        let pedidos = [
            pedido(10, &co, None),
            pedido(11, &co, Some(BETO)),
            pedido(12, &co, None),
            pedido(13, &gt, None),
            pedido(14, &co, None),
            pedido(15, &co, Some(CARLA)),
        ];
        // Ana ya tenía uno asignado de antes.
        let ya_tienen = HashMap::from([(ANA, 1)]);
        let reparto = repartir(&pedidos, &[ANA, BETO, CARLA], &carteras, &ya_tienen);
        // 11 vuelve a Beto; 15 lo gestionó Carla, pero Colombia no es suyo. Los demás de Colombia, a quien menos
        // tiene entre Ana (que ya tenía uno) y Beto, y en un empate a quien va primero; el de Guatemala, a Carla.
        assert_eq!(
            reparto.asignaciones,
            [
                (10, ANA),
                (11, BETO),
                (12, BETO),
                (13, CARLA),
                (14, ANA),
                (15, BETO)
            ]
        );
        assert_eq!(reparto.sin_quien, 0);

        // Sin nadie que atienda Guatemala (Carla no está entre quienes confirman), el 13 queda sin repartir.
        let sin_carla = repartir(&pedidos, &[ANA, BETO], &carteras, &HashMap::new());
        assert_eq!(sin_carla.sin_quien, 1);
        assert!(sin_carla.asignaciones.iter().all(|(p, _)| *p != 13));
    }
}
