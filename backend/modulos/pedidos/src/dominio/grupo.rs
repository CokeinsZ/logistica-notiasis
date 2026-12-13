//! Grupos de estado (los de `pedidos.grupo_estado`) y las reglas que sugieren el grupo de cada estado de
//! Dropi (PED-02). Son las 13 reglas de `categoria_` del Apps Script, en el mismo orden: el primer patrón que
//! coincide decide. Cada empresa puede asignar otro grupo a un estado (PED-04).

/// Grupo de un estado: lo que importa para trabajar (Mi día, el tablero, los reportes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Grupo {
    PendienteConfirmacion,
    Cancelado,
    PorDespachar,
    EnCamino,
    EnOficina,
    Novedad,
    Entregado,
    Devolucion,
    IndemnizadoPerdido,
    SinEstado,
}

impl Grupo {
    /// Todos, en el orden en que se muestran.
    pub(crate) const TODOS: [Grupo; 10] = [
        Self::PendienteConfirmacion,
        Self::Cancelado,
        Self::PorDespachar,
        Self::EnCamino,
        Self::EnOficina,
        Self::Novedad,
        Self::Entregado,
        Self::Devolucion,
        Self::IndemnizadoPerdido,
        Self::SinEstado,
    ];

    /// Clave estable (la de la base y la API).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::PendienteConfirmacion => "pendiente_confirmacion",
            Self::Cancelado => "cancelado",
            Self::PorDespachar => "por_despachar",
            Self::EnCamino => "en_camino",
            Self::EnOficina => "en_oficina",
            Self::Novedad => "novedad",
            Self::Entregado => "entregado",
            Self::Devolucion => "devolucion",
            Self::IndemnizadoPerdido => "indemnizado_perdido",
            Self::SinEstado => "sin_estado",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|g| g.clave() == clave)
    }

    /// PED-02 · El grupo que sugieren las reglas para un estado escrito como llega del origen.
    pub(crate) fn sugerido(estado: &str) -> Self {
        let e = mayusculas_sin_tildes(estado);
        let alguno = |partes: &[&str]| partes.iter().any(|p| e.contains(p));
        if e.is_empty() {
            Self::SinEstado
        } else if alguno(&[
            "INDEMNI",
            "SINIESTRO",
            "INCAUTAD",
            "COMPENSACI",
            "PERDID",
            "DESTRUCCION",
            "DISPOSICION FINAL",
            "RETENIDA POR LA DIAN",
        ]) {
            Self::IndemnizadoPerdido
        } else if alguno(&["CANCELADO", "RECHAZADO", "ANULAD"]) {
            Self::Cancelado
        } else if e == "PENDIENTE CONFIRMACION" {
            Self::PendienteConfirmacion
        } else if ["PENDIENTE", "GENERADA", "PRODUCIDA"].contains(&e.as_str())
            || alguno(&[
                "GENERANDO_GUIA",
                "ERROR_GENERANDO",
                "GUIA_GENERADA",
                "GUIA GENERADA",
                "PREPARADO PARA TRANSPORTADORA",
                "EN PROCESAMIENTO",
                "EN ALISTAMIENTO",
            ])
        {
            Self::PorDespachar
        } else if alguno(&["ENTREGADA CON BOOMERANG"]) {
            Self::Entregado
        } else if alguno(&["DEVOL", "DEVUELT", "REMITENTE", "BOOMERANG"]) {
            Self::Devolucion
        } else if alguno(&["NOVEDAD SOLUCIONADA"]) {
            Self::EnCamino
        } else if alguno(&["NOVEDAD"]) {
            Self::Novedad
        } else if alguno(&["OFICINA", "PUNTO DROOP", "PUNTO DE VENTA", "RECLAM"]) {
            Self::EnOficina
        } else if alguno(&[
            "NO ENTREGADO",
            "INTENTO",
            "ENTREGADO A TRANSPORTADORA",
            "ENTREGADA A CONEXIONES",
        ]) {
            Self::EnCamino
        } else if alguno(&[
            "ENTREG",
            "DESPACHO EFECTIVO",
            "PROCESO FINALIZADO",
            "DIGITALIZADA",
            "ARCHIVADA",
        ]) {
            Self::Entregado
        } else {
            Self::EnCamino
        }
    }
}

/// Como `sinTilde_` del script: mayúsculas, sin tildes y sin espacios a los lados.
fn mayusculas_sin_tildes(texto: &str) -> String {
    texto
        .trim()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'A',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'E',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'O',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
            'ñ' | 'Ñ' => 'N',
            otro => otro.to_ascii_uppercase(),
        })
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::Grupo::*;
    use super::*;

    /// Los 37 estados que trajo Dropi en un día de cambios (30/11/2026) y los del 29/11, con el grupo que
    /// les daba el sistema actual.
    #[test]
    fn los_estados_conocidos_de_dropi_quedan_como_en_el_sistema_actual() {
        let casos = [
            ("PENDIENTE CONFIRMACION", PendienteConfirmacion),
            ("PENDIENTE", PorDespachar),
            ("EN PROCESAMIENTO", PorDespachar),
            ("GUIA_GENERADA", PorDespachar),
            ("ASIGNADO", EnCamino),
            ("EN BODEGA ORIGEN", EnCamino),
            ("ENTREGADO A TRANSPORTADORA", EnCamino),
            ("EN TERMINAL ORIGEN", EnCamino),
            ("EN BODEGA TRANSPORTADORA", EnCamino),
            ("EN DESPACHO", EnCamino),
            ("EN RUTA", EnCamino),
            ("EN TERMINAL DESTINO", EnCamino),
            ("BODEGA DESTINO", EnCamino),
            ("EN BODEGA DESTINO", EnCamino),
            ("EN REPARTO", EnCamino),
            ("INTENTO DE ENTREGA", EnCamino),
            ("NOVEDAD", Novedad),
            ("NOVEDAD SOLUCIONADA", EnCamino),
            ("RECLAME EN OFICINA", EnOficina),
            ("ENTREGADO", Entregado),
            ("CANCELADO", Cancelado),
            ("RECHAZADO", Cancelado),
            ("DEVOLUCION", Devolucion),
            ("DEVOLUCION EN BODEGA", Devolucion),
            ("TRANSITO A DEVOLUCION PROVEEDOR", Devolucion),
            ("EN REEXPEDICION", EnCamino),
            ("TELEMERCADEO", EnCamino),
            ("EN BODEGA DROPI", EnCamino),
        ];
        for (estado, grupo) in casos {
            assert_eq!(Grupo::sugerido(estado), grupo, "{estado}");
        }
    }

    #[test]
    fn el_orden_de_las_reglas_decide() {
        // Cancelado gana a «pendiente»; «entregada con boomerang» es entregado, pero «boomerang» solo es
        // devolución; «novedad solucionada» sigue en camino; «no entregado» no es entregado.
        assert_eq!(Grupo::sugerido("PEDIDO ANULADO PENDIENTE"), Cancelado);
        assert_eq!(Grupo::sugerido("ENTREGADA CON BOOMERANG"), Entregado);
        assert_eq!(Grupo::sugerido("BOOMERANG"), Devolucion);
        assert_eq!(Grupo::sugerido("NO ENTREGADO"), EnCamino);
        assert_eq!(Grupo::sugerido("DEVUELTO AL REMITENTE"), Devolucion);
        assert_eq!(Grupo::sugerido("SINIESTRO"), IndemnizadoPerdido);
        assert_eq!(Grupo::sugerido("RETENIDA POR LA DIAN"), IndemnizadoPerdido);
        assert_eq!(Grupo::sugerido("PUNTO DROOP"), EnOficina);
        assert_eq!(Grupo::sugerido("DESPACHO EFECTIVO"), Entregado);
    }

    #[test]
    fn sin_tildes_ni_mayusculas_y_vacio_es_sin_estado() {
        assert_eq!(
            Grupo::sugerido("  pendiente confirmación "),
            PendienteConfirmacion
        );
        assert_eq!(Grupo::sugerido("Devolución"), Devolucion);
        assert_eq!(Grupo::sugerido("   "), SinEstado);
        assert_eq!(Grupo::sugerido("UN ESTADO QUE NUNCA SE HA VISTO"), EnCamino);
    }

    #[test]
    fn las_claves_van_y_vuelven() {
        for grupo in Grupo::TODOS {
            assert_eq!(Grupo::desde_clave(grupo.clave()), Some(grupo));
        }
        assert_eq!(Grupo::desde_clave("otro"), None);
    }
}
