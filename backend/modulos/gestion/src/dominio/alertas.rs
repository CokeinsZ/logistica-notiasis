//! GES-14 · Las alertas configurables de un pedido, además de la de precio (GES-13): dirección incompleta, otro
//! pedido activo del cliente, su historial de devoluciones y cancelados, cantidad inusual y cliente marcado
//! (CLI-04). Cada una se enciende en los ajustes, salvo la de cliente marcado: una marca la pone alguien a
//! propósito, así que sale siempre.

use nucleo::texto::normalizar;

use super::pedido::Pedido;

/// Los grupos de un pedido que todavía no termina: el cliente lo está esperando.
const ACTIVOS: [&str; 5] = [
    "pendiente_confirmacion",
    "por_despachar",
    "en_camino",
    "en_oficina",
    "novedad",
];

/// Las palabras de una dirección (las del sistema anterior), ya en mayúsculas y sin tildes.
const PALABRAS_DE_DIRECCION: [&str; 33] = [
    "CALLE",
    "CL",
    "CLL",
    "CARRERA",
    "CRA",
    "CR",
    "KR",
    "KRA",
    "AV",
    "AVENIDA",
    "AVDA",
    "DIAGONAL",
    "DG",
    "TRANSVERSAL",
    "TV",
    "TR",
    "MZ",
    "MANZANA",
    "LOTE",
    "LT",
    "CASA",
    "VEREDA",
    "VDA",
    "FINCA",
    "KM",
    "KILOMETRO",
    "SECTOR",
    "CORREGIMIENTO",
    "CONJUNTO",
    "TORRE",
    "APTO",
    "BLOQUE",
    "OFICINA",
];

/// Un pedido del cliente (`pedidos`, sin los retirados).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PedidoDelCliente {
    pub(crate) cliente: i64,
    pub(crate) id: i64,
    /// El número en Dropi.
    pub(crate) id_externo: i64,
    pub(crate) grupo: String,
}

/// Una marca vigente del cliente (`clientes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MarcaDelCliente {
    /// `requiere_anticipo`, `no_despachar`, `fraude` o `preferente`.
    pub(crate) tipo: &'static str,
    pub(crate) motivo: String,
}

/// Los demás pedidos del cliente, si alguno terminó devuelto o cancelado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Historial {
    pub(crate) pedidos: u32,
    pub(crate) devoluciones: u32,
    pub(crate) cancelados: u32,
}

/// Qué alertas salen (de los ajustes de la empresa).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ReglasDeAlertas {
    pub(crate) direccion: bool,
    pub(crate) otro_pedido: bool,
    pub(crate) historial: bool,
    /// Desde cuántas unidades es inusual, si se avisa.
    pub(crate) cantidad: Option<u32>,
}

impl ReglasDeAlertas {
    /// Si alguna necesita los demás pedidos del cliente.
    pub(crate) fn miran_otros_pedidos(&self) -> bool {
        self.otro_pedido || self.historial
    }
}

/// Las alertas de un pedido (las encendidas que aplican).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Alertas {
    pub(crate) direccion_incompleta: bool,
    /// Los demás pedidos activos del cliente, en el orden en que llegaron (del más nuevo al más viejo).
    pub(crate) otros_activos: Vec<PedidoDelCliente>,
    pub(crate) historial: Option<Historial>,
    /// Las unidades del pedido, si son inusuales.
    pub(crate) unidades: Option<u32>,
    pub(crate) marcas: Vec<MarcaDelCliente>,
}

impl Alertas {
    /// `del_cliente`: pedidos de su cliente (puede traer los de otros clientes y el mismo pedido: se ignoran).
    pub(crate) fn de(
        pedido: &Pedido,
        reglas: ReglasDeAlertas,
        del_cliente: &[PedidoDelCliente],
        marcas: Vec<MarcaDelCliente>,
    ) -> Self {
        let otros: Vec<&PedidoDelCliente> = del_cliente
            .iter()
            .filter(|p| p.id != pedido.id && Some(p.cliente) == pedido.cliente_id)
            .collect();
        let otros_activos = if reglas.otro_pedido {
            otros
                .iter()
                .filter(|p| ACTIVOS.contains(&p.grupo.as_str()))
                .map(|p| (*p).clone())
                .collect()
        } else {
            Vec::new()
        };
        let historial = if reglas.historial {
            let mut h = Historial::default();
            for p in &otros {
                h.pedidos += 1;
                match p.grupo.as_str() {
                    "devolucion" => h.devoluciones += 1,
                    "cancelado" => h.cancelados += 1,
                    _ => {}
                }
            }
            (h.devoluciones + h.cancelados > 0).then_some(h)
        } else {
            None
        };
        let unidades = pedido.unidades();
        Self {
            direccion_incompleta: reglas.direccion && !direccion_completa(&pedido.direccion),
            otros_activos,
            historial,
            unidades: reglas
                .cantidad
                .filter(|desde| unidades >= *desde)
                .map(|_| unidades),
            marcas,
        }
    }

    pub(crate) fn alguna(&self) -> bool {
        self.direccion_incompleta
            || !self.otros_activos.is_empty()
            || self.historial.is_some()
            || self.unidades.is_some()
            || !self.marcas.is_empty()
    }
}

/// Como `dirCompleta_` del sistema anterior: al menos 8 caracteres, algún número, y un «#», un número con «No.»
/// («No. 12», «N°12») o una palabra de dirección (calle, carrera, manzana, casa, vereda, km…).
pub(crate) fn direccion_completa(direccion: &str) -> bool {
    let texto = normalizar(direccion).to_uppercase();
    let letras: Vec<char> = texto.chars().collect();
    if letras.len() < 8 || !letras.iter().any(char::is_ascii_digit) {
        return false;
    }
    if texto.contains('#') {
        return true;
    }
    let de_palabra = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let con_numero = (0..letras.len()).any(|i| {
        if letras[i] != 'N' || (i > 0 && de_palabra(letras[i - 1])) {
            return false;
        }
        let mut j = i + 1;
        for opcional in [
            |c: char| matches!(c, 'O' | '°' | 'º'),
            |c: char| c == '.',
            char::is_whitespace,
        ] {
            if letras.get(j).is_some_and(|c| opcional(*c)) {
                j += 1;
            }
        }
        letras.get(j).is_some_and(char::is_ascii_digit)
    });
    con_numero
        || texto
            .split(|c: char| !de_palabra(c))
            .any(|palabra| PALABRAS_DE_DIRECCION.contains(&palabra))
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;
    use crate::dominio::Linea;
    use crate::dominio::pedido::pruebas::pedido;

    #[test]
    fn la_direccion_esta_completa_con_numero_y_una_senal_de_direccion() {
        for completa in [
            "Calle 10 # 20-30",
            "Cra 45 No. 12-34",
            "Mz 4 casa 12 barrio El Prado",
            "Vereda La Esperanza km 5",
            "N°12-30 Prado",
            "Nº 12 - 30, barrio Prado",
            "Diagonal 34 sur 23-12",
            "Kilómetro 3 vía al mar",
            "barrio prado #12",
        ] {
            assert!(direccion_completa(completa), "{completa}");
        }
        for incompleta in [
            "Barrio el centro, frente a la iglesia",
            "Centro 123",
            "Cl 5",
            "Avenida Siempre Viva",
            "CALLE10 BARRIO 5",
            "Granada 2 piso",
            "",
        ] {
            assert!(!direccion_completa(incompleta), "{incompleta}");
        }
    }

    fn del_cliente(cliente: i64, id: i64, grupo: &str) -> PedidoDelCliente {
        PedidoDelCliente {
            cliente,
            id,
            id_externo: 70_000 + id,
            grupo: grupo.into(),
        }
    }

    const TODAS: ReglasDeAlertas = ReglasDeAlertas {
        direccion: true,
        otro_pedido: true,
        historial: true,
        cantidad: Some(4),
    };

    #[test]
    fn cada_alerta_sale_si_esta_encendida_y_aplica() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.direccion = "Barrio centro".into();
        p.lineas.push(Linea {
            producto: None,
            nombre: "Serum".into(),
            cantidad: 2,
        });
        let otros = [
            del_cliente(1, 1, "pendiente_confirmacion"), // el mismo pedido
            del_cliente(1, 2, "en_camino"),
            del_cliente(1, 3, "devolucion"),
            del_cliente(1, 4, "cancelado"),
            del_cliente(1, 5, "entregado"),
            del_cliente(2, 6, "devolucion"), // otro cliente
        ];
        let marcas = vec![MarcaDelCliente {
            tipo: "requiere_anticipo",
            motivo: "Devolvió dos".into(),
        }];

        let alertas = Alertas::de(&p, TODAS, &otros, marcas.clone());
        assert!(alertas.direccion_incompleta);
        assert_eq!(alertas.otros_activos, [del_cliente(1, 2, "en_camino")]);
        assert_eq!(
            alertas.historial,
            Some(Historial {
                pedidos: 4,
                devoluciones: 1,
                cancelados: 1
            })
        );
        assert_eq!(alertas.unidades, Some(4));
        assert_eq!(alertas.marcas, marcas);
        assert!(alertas.alguna());

        // Apagadas, solo queda la marca.
        let apagadas = Alertas::de(&p, ReglasDeAlertas::default(), &otros, marcas.clone());
        assert_eq!(
            apagadas,
            Alertas {
                marcas,
                ..Alertas::default()
            }
        );
        assert!(!ReglasDeAlertas::default().miran_otros_pedidos());

        // Sin devoluciones ni cancelados no hay alerta de historial; 4 unidades no es inusual desde 5.
        let buenos = [del_cliente(1, 5, "entregado")];
        let reglas = ReglasDeAlertas {
            cantidad: Some(5),
            ..TODAS
        };
        let sin = Alertas::de(&p, reglas, &buenos, Vec::new());
        assert_eq!(sin.historial, None);
        assert_eq!(sin.unidades, None);
        assert!(sin.otros_activos.is_empty());

        // Sin cliente reconocido no hay otros pedidos.
        p.cliente_id = None;
        p.direccion = "Calle 10 # 20-30".into();
        assert!(!Alertas::de(&p, reglas, &otros, Vec::new()).alguna());
    }
}
