//! Semáforo de Mi día (GES-01): la antigüedad de un pedido pendiente. Creado hoy es «Día 1» (verde), ayer
//! «Día 2» (amarillo) y antier o antes «Día 3 o más» (rojo): ese día se define, confirmar o cancelar.

use jiff::civil::Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Color {
    /// Día 3 o más: va primero en la ruta.
    Rojo,
    /// Día 2.
    Amarillo,
    /// Día 1.
    Verde,
}

impl Color {
    /// En el orden de la ruta del día: primero los más viejos.
    pub(crate) const RUTA: [Self; 3] = [Self::Rojo, Self::Amarillo, Self::Verde];

    /// Días completos entre el día del pedido y hoy (un pedido «del futuro», por la diferencia de zonas,
    /// cuenta como de hoy).
    pub(crate) fn dias(creado: Date, hoy: Date) -> i32 {
        (hoy - creado).get_days().max(0)
    }

    pub(crate) fn de(creado: Date, hoy: Date) -> Self {
        match Self::dias(creado, hoy) {
            0 => Self::Verde,
            1 => Self::Amarillo,
            _ => Self::Rojo,
        }
    }

    /// Clave para la API (`dia_1`, `dia_2`, `dia_3`).
    pub(crate) const fn clave(self) -> &'static str {
        match self {
            Self::Verde => "dia_1",
            Self::Amarillo => "dia_2",
            Self::Rojo => "dia_3",
        }
    }

    pub(crate) fn desde_clave(clave: &str) -> Option<Self> {
        Self::RUTA.into_iter().find(|c| c.clave() == clave)
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn hoy_verde_ayer_amarillo_antier_rojo() {
        let hoy = date(2026, 12, 4);
        assert_eq!(Color::de(hoy, hoy), Color::Verde);
        assert_eq!(Color::de(date(2026, 12, 3), hoy), Color::Amarillo);
        assert_eq!(Color::de(date(2026, 12, 2), hoy), Color::Rojo);
        assert_eq!(Color::de(date(2026, 11, 1), hoy), Color::Rojo);
        // Cruza el fin de mes y de año sin problema.
        assert_eq!(Color::de(date(2026, 12, 31), date(2027, 1, 1)), Color::Amarillo);
        assert_eq!(Color::dias(date(2026, 12, 5), hoy), 0);
    }

    #[test]
    fn la_ruta_va_del_mas_viejo_al_mas_nuevo() {
        assert_eq!(Color::RUTA, [Color::Rojo, Color::Amarillo, Color::Verde]);
        for color in Color::RUTA {
            assert_eq!(Color::desde_clave(color.clave()), Some(color));
        }
    }
}
